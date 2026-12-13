// 첫 쪽은 흰색, 둘째 쪽은 검은색인 PDF를 만든다.
pub fn two_pages() -> Vec<u8> {
    let mut data = String::from("%PDF-1.4\n");
    let commands = "0 g 0 0 100 50 re f\n";
    let stream = format!(
        "<< /Length {} >>\nstream\n{commands}endstream",
        commands.len()
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 100 50] /Resources << >> >>",
        "<< /Type /Page /Parent 2 0 R >>",
        "<< /Type /Page /Parent 2 0 R /Contents 5 0 R >>",
        &stream,
    ];
    let mut xref = String::from("xref\n0 6\n0000000000 65535 f \n");
    for (i, obj) in objects.iter().enumerate() {
        xref.push_str(&format!("{:010} 00000 n \n", data.len()));
        data.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", i + 1));
    }
    let offset = data.len();
    data.push_str(&format!(
        "{xref}trailer\n<< /Root 1 0 R /Size 6 >>\nstartxref\n{offset}\n%%EOF\n"
    ));
    data.into_bytes()
}
