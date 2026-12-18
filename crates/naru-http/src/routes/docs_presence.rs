use super::*;
use axum::extract::ws::{Message, WebSocket};
use std::{collections::HashMap, sync::Mutex, time::Duration};
use tokio::time::{Instant, MissedTickBehavior, interval, timeout};

#[derive(Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum LiveJoin {
    Presence {
        /// 루트는 null이다. 회원과 세션은 서버에서만 결정한다.
        #[serde(rename = "pageId")]
        page_id: Option<Uuid>,
    },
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
pub struct Rooms(Arc<Mutex<HashMap<Uuid, DocumentAccess>>>);

struct Connection {
    rooms: Rooms,
    key: Uuid,
}

impl Rooms {
    fn enter(&self, access: DocumentAccess) -> Connection {
        let key = Uuid::new_v4();
        self.0.lock().unwrap().insert(key, access);
        Connection {
            rooms: self.clone(),
            key,
        }
    }
    fn sessions(&self, access: DocumentAccess) -> Vec<Uuid> {
        self.0
            .lock()
            .unwrap()
            .values()
            .filter(|peer| peer.document_id == access.document_id && peer.page_id == access.page_id)
            .map(|peer| peer.session_id)
            .collect()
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
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Pong(_))) => { alive=Instant::now();continue; }
                Some(Ok(Message::Ping(_))) => continue,
                Some(Ok(Message::Text(text))) if connection.is_none()=>{
                    let Ok(LiveJoin::Presence{page_id})=serde_json::from_str(&text) else {break};
                    access.page_id=page_id;
                    connection=Some(rooms.enter(access));
                    pulse=Instant::now();
                    alive=pulse;
                    ticker.reset_immediately();
                }
                _ => break,
            },
            _ = ticker.tick() => {
                let mut peers=Vec::new();
                if connection.is_some() {
                    if alive.elapsed()>Duration::from_secs(20){break;}
                    peers=rooms.sessions(access);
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
                let roster=LivePresence{presence:members.into_iter().map(|m|LivePerson{name:m.name,mine:m.mine,connections:m.connections}).collect()};
                let check=pulse.elapsed()>=Duration::from_secs(5);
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
