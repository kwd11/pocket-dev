//! Run inside the old Pocket Dev, then type the code in the new one.
#[path = "../send.rs"]
mod send;
use std::io::Read;

fn main() -> std::io::Result<()> {
    let server = std::net::TcpListener::bind(("127.0.0.1", 8455))?;
    println!("Measuring this Ubuntu, about a minute...");
    let size = send::size("/");
    let mut random = [0; 8];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
    let code = format!("{:08}", u64::from_ne_bytes(random) % 100_000_000);
    println!("{} MB to send.\nCODE {code}", size / 1_000_000);
    send::send(server, "/", size, &code)?;
    println!("SENT");
    Ok(())
}
