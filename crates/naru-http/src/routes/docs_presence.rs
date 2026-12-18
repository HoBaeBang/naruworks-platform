use super::*;
use axum::extract::ws::{Message, WebSocket};
use naru_core::application::docs::{CursorSpan, LiveCursor, LiveMember, LivePeer};
use std::{collections::HashMap, sync::Mutex, time::Duration};
use tokio::time::{Instant, MissedTickBehavior, interval, timeout};

#[derive(Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum LiveJoin {
    Presence {
        /// 루트는 null이다. 회원과 세션은 서버에서만 결정한다.
        #[serde(rename = "pageId")]
        page_id: Option<Uuid>,
        /// 기존 접속자 전용 클라이언트에는 위치 프레임을 보내지 않는다.
        #[serde(default)]
        cursors: bool,
    },
    Cursor {
        #[serde(rename = "baseSeq")]
        base_seq: i64,
        /// 빈 배열은 위치를 지운다. 최대 8문단.
        spans: Vec<LiveSpan>,
        backward: bool,
    },
}

#[derive(Serialize, Deserialize, PartialEq, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LiveSpan {
    block_id: Uuid,
    block_seq: i64,
    /// UTF-16 위치. 끝 위치는 제외한다.
    start: u32,
    end: u32,
}

#[derive(Serialize, PartialEq, ToSchema)]
pub struct RemoteCursor {
    name: Option<String>,
    spans: Vec<LiveSpan>,
    backward: bool,
}

#[derive(Serialize, PartialEq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LiveCursors {
    base_seq: i64,
    cursors: Vec<RemoteCursor>,
}

fn position(
    base_seq: i64,
    spans: Vec<LiveSpan>,
    backward: bool,
    current: bool,
) -> Option<LiveCursor> {
    if !current || !(1..=8).contains(&spans.len()) {
        return None;
    }
    let spans = spans
        .into_iter()
        .map(|s| CursorSpan {
            block_id: s.block_id,
            block_seq: s.block_seq,
            start: s.start,
            end: s.end,
        })
        .collect();
    Some(LiveCursor {
        base_seq,
        backward,
        spans,
    })
}

impl LiveCursors {
    fn from_members(base_seq: i64, members: &[LiveMember]) -> Self {
        let mut cursors = Vec::new();
        for member in members {
            for cursor in &member.cursors {
                let spans = cursor
                    .spans
                    .iter()
                    .map(|s| LiveSpan {
                        block_id: s.block_id,
                        block_seq: s.block_seq,
                        start: s.start,
                        end: s.end,
                    })
                    .collect();
                cursors.push(RemoteCursor {
                    name: member.name.clone(),
                    backward: cursor.backward,
                    spans,
                });
            }
        }
        Self { base_seq, cursors }
    }
}

#[derive(Serialize, ToSchema, PartialEq)]
pub struct LivePerson {
    name: Option<String>,
    mine: bool,
    connections: usize,
}

#[derive(Serialize, ToSchema, PartialEq)]
pub struct LivePresence {
    presence: Vec<LivePerson>,
}

// 라우터마다 독립된 임시 상태다. 잠금을 잡은 채 DB 조회나 네트워크 전송을 하지 않는다.
#[derive(Clone, Default)]
pub struct Rooms(Arc<Mutex<HashMap<Uuid, Participant>>>);

struct Participant {
    access: DocumentAccess,
    cursor: Option<(Instant, LiveCursor)>,
}

struct Connection {
    rooms: Rooms,
    key: Uuid,
}

impl Rooms {
    fn enter(&self, access: DocumentAccess) -> Connection {
        let key = Uuid::new_v4();
        self.0.lock().unwrap().insert(
            key,
            Participant {
                access,
                cursor: None,
            },
        );
        Connection {
            rooms: self.clone(),
            key,
        }
    }
    fn peers(&self, access: DocumentAccess, cursors: bool) -> Vec<LivePeer> {
        self.0
            .lock()
            .unwrap()
            .values()
            .filter(|peer| {
                peer.access.document_id == access.document_id
                    && peer.access.page_id == access.page_id
            })
            .map(|peer| LivePeer {
                session_id: peer.access.session_id,
                cursor: peer
                    .cursor
                    .as_ref()
                    .filter(|(when, _)| cursors && when.elapsed() < Duration::from_secs(6))
                    .map(|(_, c)| c.clone()),
            })
            .collect()
    }
}
impl Connection {
    fn update(&self, cursor: Option<LiveCursor>) {
        if let Some(p) = self.rooms.0.lock().unwrap().get_mut(&self.key) {
            p.cursor = cursor.map(|c| (Instant::now(), c));
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.rooms.0.lock().unwrap().remove(&self.key);
    }
}

async fn send(socket: &mut WebSocket, message: Message) -> bool {
    matches!(
        timeout(Duration::from_secs(2), socket.send(message)).await,
        Ok(Ok(()))
    )
}

pub(super) async fn subscribe(
    mut socket: WebSocket,
    repo: Arc<dyn DocsRepository>,
    mut access: DocumentAccess,
    can_edit: bool,
    rooms: Rooms,
) {
    let mut ticker = interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut sent = None;
    let mut connection = None;
    let mut last = None;
    let mut pulse = Instant::now();
    let mut alive = pulse;
    let mut cursors = false;
    let mut previous = None;
    let mut window = pulse;
    let mut updates = 0;
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Pong(_))) => { alive=Instant::now();continue; }
                Some(Ok(Message::Ping(_))) => continue,
                Some(Ok(Message::Text(text))) if connection.is_none()=>{
                    let Ok(LiveJoin::Presence{page_id,cursors:enabled})=serde_json::from_str(&text) else {break};
                    cursors=enabled;
                    access.page_id=page_id;
                    connection=Some(rooms.enter(access));
                    pulse=Instant::now();
                    alive=pulse;
                    ticker.reset_immediately();
                }
                Some(Ok(Message::Text(text))) if cursors=>{
                    // 위치 입력으로 순번 조회를 앞당기지 않는다. 연결별 상한은 초당 8회다.
                    if window.elapsed()>=Duration::from_secs(1){window=Instant::now();updates=0;}
                    updates+=1;
                    if updates>8 {break;}
                    let Ok(LiveJoin::Cursor{base_seq,spans,backward})=serde_json::from_str(&text) else {break};
                    let Some(joined)=&connection else {break};
                    let current=matches!(sent,Some((seq,_)) if seq==base_seq);
                    joined.update(position(base_seq,spans,backward,current));
                }
                _ => break,
            },
            _ = ticker.tick() => {
                let mut peers=Vec::new();
                if connection.is_some() {
                    if alive.elapsed()>Duration::from_secs(20){break;}
                    peers=rooms.peers(access,cursors);
                }
                let Ok(Ok((head,members)))=timeout(Duration::from_secs(5),repo.live_head(access,&peers)).await else {break};
                if can_edit != head.can_edit { break; }
                let current = (head.head_seq, head.review);
                if sent != Some(current) {
                    let mut update = serde_json::json!({"headSeq":head.head_seq});
                    if head.rows.seq>0 {update["rowSeq"]=serde_json::json!(head.rows.seq);}
                    if head.column_seq>0 {
                        update["columnSeq"]=serde_json::json!(head.column_seq);
                    }
                    if !send(&mut socket,Message::Text(update.to_string().into())).await {break;}
                    sent=Some(current);
                }
                if connection.is_none(){continue;}
                let check=pulse.elapsed()>=Duration::from_secs(5);
                if cursors {
                    if members.is_empty() && let Some(joined)=&connection {joined.update(None);}
                    let frame=LiveCursors::from_members(head.head_seq,&members);
                    if (!frame.cursors.is_empty() || previous.is_some()) && (check || previous.as_ref()!=Some(&frame)) {
                        let Ok(event)=serde_json::to_string(&frame) else {break};
                        if !send(&mut socket,Message::Text(event.into())).await{break;}
                        previous=(!frame.cursors.is_empty()).then_some(frame);
                    }
                }
                let roster=LivePresence{presence:members.into_iter().map(|m|LivePerson{name:m.name,mine:m.mine,connections:m.connections}).collect()};
                if check || last.as_ref()!=Some(&roster) {
                    let Ok(event)=serde_json::to_string(&roster) else {break};
                    if !send(&mut socket, Message::Text(event.into())).await {break;}
                    last=Some(roster);
                }
                if check {
                    if !send(&mut socket,Message::Ping(Default::default())).await{break;}
                    pulse=Instant::now();
                }
            }
        }
    }
    drop(connection);
    let _ = timeout(Duration::from_secs(1), socket.send(Message::Close(None))).await;
}
