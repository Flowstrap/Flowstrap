//! Local Discord Rich Presence. Only HANDSHAKE, SET_ACTIVITY and PONG are sent.
use serde_json::{json,Value};
use std::fs::File;
use std::io::{self,Read,Write};
use std::time::{Duration,Instant};

#[derive(Default)]
pub(super) struct Presence {
    connection:Option<Connection>,
    retry:Option<Instant>,
    warned:bool,
}

impl Presence {
    pub fn clear(&mut self) {
        if let Some(mut conn)=self.connection.take(){
            if conn.ready {let _=conn.send(Value::Null);}
        }
        self.warned=false;
        self.retry=None;
    }

    pub fn update(&mut self,id:&str,activity:Value)->Result<(),&'static str>{
        if self.connection.as_ref().is_some_and(|c|c.id!=id){self.clear();}
        if self.retry.is_some_and(|t|Instant::now()<t){return Ok(());}
        let result=(||{
            if self.connection.is_none(){self.connection=Some(Connection::open(id)?);}
            let conn=self.connection.as_mut().unwrap();
            conn.poll()?;
            if conn.ready && conn.sent!=activity {conn.send(activity)?;}
            if conn.ready {self.warned=false;}
            Ok::<_,io::Error>(())
        })();
        if result.is_err(){
            self.connection=None;
            self.retry=Some(Instant::now()+Duration::from_secs(30));
            if !self.warned {
                self.warned=true;
                return Err("Discord 状态未连接。请检查桌面客户端及 Application ID，稍后将自动重试。");
            }
        }
        Ok(())
    }
}

struct Connection {
    pipe:File,
    id:String,
    opened:Instant,
    ready:bool,
    input:Vec<u8>,
    sent:Value,
    nonce:u64,
}

impl Connection {
    fn open(id:&str)->io::Result<Self>{
        let pipe=(0..10).find_map(|n|File::options().read(true).write(true)
            .open(format!(r"\\?\pipe\discord-ipc-{n}")).ok()).ok_or(io::ErrorKind::NotConnected)?;
        let mut conn=Self{pipe,id:id.into(),opened:Instant::now(),ready:false,input:Vec::new(),sent:Value::Null,nonce:0};
        conn.frame(0,&serde_json::to_vec(&json!({"v":1,"client_id":id}))?)?;
        Ok(conn)
    }

    fn frame(&mut self,op:u32,data:&[u8])->io::Result<()>{
        let mut frame=Vec::with_capacity(8+data.len());
        frame.extend(op.to_le_bytes());
        frame.extend((data.len() as u32).to_le_bytes());
        frame.extend(data);
        self.pipe.write_all(&frame)
    }

    fn send(&mut self,activity:Value)->io::Result<()>{
        self.nonce+=1;
        let msg=json!({"cmd":"SET_ACTIVITY","args":{"pid":std::process::id(),"activity":activity},"nonce":self.nonce.to_string()});
        self.frame(1,&serde_json::to_vec(&msg)?)?;
        self.sent=activity;
        Ok(())
    }

    #[cfg(windows)]
    fn available(&self)->io::Result<u32>{
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        let mut n=0;
        // Check availability without blocking the log reader on an idle IPC pipe.
        let ok=unsafe{PeekNamedPipe(self.pipe.as_raw_handle(),std::ptr::null_mut(),0,std::ptr::null_mut(),&mut n,std::ptr::null_mut())};
        if ok==0 {return Err(io::Error::last_os_error());}
        Ok(n)
    }

    #[cfg(not(windows))]
    fn available(&self)->io::Result<u32>{Err(io::ErrorKind::Unsupported.into())}

    fn poll(&mut self)->io::Result<()>{
        let n=self.available()?;
        if n>0 {
            let mut bytes=vec![0;n.min(65536) as usize];
            let count=self.pipe.read(&mut bytes)?;
            self.input.extend_from_slice(&bytes[..count]);
        }
        while self.input.len()>=8 {
            let op=u32::from_le_bytes(self.input[..4].try_into().unwrap());
            let len=u32::from_le_bytes(self.input[4..8].try_into().unwrap()) as usize;
            if len>65536 {return Err(io::ErrorKind::InvalidData.into());}
            if self.input.len()<8+len {break;}
            let payload=self.input[8..8+len].to_vec();
            self.input.drain(..8+len);
            match op {
                1=>match serde_json::from_slice::<Value>(&payload)?["evt"].as_str(){
                    Some("READY")=>self.ready=true,
                    Some("ERROR")=>return Err(io::ErrorKind::InvalidData.into()),
                    _=>{}
                },
                3=>self.frame(4,&payload)?,
                4=>{},
                _=>return Err(io::ErrorKind::ConnectionAborted.into()),
            }
        }
        if !self.ready && self.opened.elapsed()>Duration::from_secs(8){return Err(io::ErrorKind::TimedOut.into());}
        Ok(())
    }
}
