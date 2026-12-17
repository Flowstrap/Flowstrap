//! Follow only fresh Player log records. No log line, job ID or server IP is persisted.
use super::*;
use regex::Regex;
use std::io::{Read, Seek, SeekFrom};
use std::net::Ipv4Addr;
use std::sync::mpsc;
use std::time::{Instant, SystemTime};

#[cfg(windows)]
pub(super) fn running(exe:&str)->Result<Vec<u32>,String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{Foundation::INVALID_HANDLE_VALUE, System::Diagnostics::ToolHelp::*};
    // The snapshot is read-only. It contains process names and IDs, not process memory.
    let raw=unsafe{CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0)};
    if raw==INVALID_HANDLE_VALUE {return Err(io_error(std::io::Error::last_os_error()));}
    let handle=unsafe{OwnedHandle::from_raw_handle(raw)};
    let mut entry=PROCESSENTRY32W{dwSize:std::mem::size_of::<PROCESSENTRY32W>() as u32,..Default::default()};
    let mut more=unsafe{Process32FirstW(handle.as_raw_handle(),&mut entry)};
    let mut ids=Vec::new();
    while more!=0 {
        let end=entry.szExeFile.iter().position(|&c|c==0).unwrap_or(entry.szExeFile.len());
        if String::from_utf16_lossy(&entry.szExeFile[..end]).eq_ignore_ascii_case(exe) {ids.push(entry.th32ProcessID);}
        more=unsafe{Process32NextW(handle.as_raw_handle(),&mut entry)};
    }
    Ok(ids)
}

#[cfg(not(windows))]
pub(super) fn running(_: &str)->Result<Vec<u32>,String>{Err("仅支持 Windows".into())}

#[derive(Clone, Default)]
pub(super) struct Preferences {
    since: Option<SystemTime>,
    location: bool,
    discord: Option<String>,
    join: bool,
}

pub(super) fn configure(app:&AppHandle,config:&Value){
    let state=app.state::<RuntimeState>();
    if !enabled(config,"activityTracking") {
        *lock(&state.tracking)=Preferences::default();
        let _=app.emit("flowstrap:activity",ActivityEvent{active:false,changed:false,title:String::new(),region:String::new()});
        return;
    }
    {
        let mut prefs=lock(&state.tracking);
        prefs.since.get_or_insert_with(SystemTime::now);
        prefs.location=enabled(config,"serverLocation");
        prefs.discord=if enabled(config,"discordRpc") {
            let id=config["integrations"]["discordAppId"].as_str().unwrap_or_default();
            ((16..=20).contains(&id.len()) && id.bytes().all(|b|b.is_ascii_digit()) && !id.starts_with('0'))
                .then(||id.to_owned())
        } else {None};
        prefs.join=enabled(config,"discordJoin");
    }
    if !state.watcher.swap(true,Ordering::AcqRel) {
        let app=app.clone();
        thread::spawn(move ||watch(app));
    }
}

#[derive(Default)]
struct Tail { path: PathBuf, offset: u64, partial: Vec<u8> }

impl Tail {
    fn newest(root:&Path,since:Option<SystemTime>)->Option<PathBuf>{
        guard_path(root).ok()?;
        fs::read_dir(root).ok()?.flatten().filter_map(|entry| {
            let name=entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.contains("_player_") || name.contains("crashhandler") || !name.ends_with(".log"){return None;}
            let meta=fs::symlink_metadata(entry.path()).ok()?;
            if is_link(&meta) || !meta.is_file() || since.is_some_and(|since|meta.modified().ok().is_none_or(|modified|modified<since)) {return None;}
            Some((meta.created().ok()?,entry.path()))
        }).max().map(|(_,p)|p)
    }

    fn read(&mut self,path:PathBuf,initial_lookback:u64)->std::io::Result<(bool,Vec<u8>)>{
        let mut file=fs::File::open(&path)?;
        let len=file.metadata()?.len();
        let rotated=self.path!=path || len<self.offset;
        if rotated {
            self.path=path;
            self.partial.clear();
            self.offset=len.saturating_sub(initial_lookback);
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let limit=if rotated {initial_lookback}else{1024*1024};
        self.offset+=file.take(limit).read_to_end(&mut self.partial)? as u64;
        let end=self.partial.iter().rposition(|&b|b==b'\n').map_or(0,|p|p+1);
        let full=self.partial.drain(..end).collect();
        if self.partial.len()>65536 {self.partial.clear();}
        Ok((rotated,full))
    }
}

struct Candidate { place:u64, job:String, ip:Ipv4Addr, seen:Instant }
struct Signals { joining:Regex, relay:Regex, joined:Regex, pending:Option<Candidate> }
enum Signal { Leave, Join(Candidate) }

impl Signals {
    fn new()->Self {
        Self {
            joining:Regex::new(r"\[FLog::Output\] ! Joining game '([0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12})' place ([1-9][0-9]{0,19}) at ([0-9.]+)").unwrap(),
            relay:Regex::new(r"\[FLog::Network\] UDMUX Address = ([0-9.]+), Port = [0-9]+ \| RCC Server Address = ([0-9.]+),").unwrap(),
            joined:Regex::new(r"\[FLog::Network\] serverId: ([0-9.]+)\|[0-9]+").unwrap(),
            pending:None,
        }
    }
    fn parse(&mut self,line:&str,since:SystemTime)->Option<Signal>{
        if !line.contains("[FLog::") {return None;}
        let (stamp,_)=line.split_once(',')?;
        let stamp=chrono::DateTime::parse_from_rfc3339(stamp).ok()?;
        if stamp<chrono::DateTime::<Utc>::from(since) {return None;}
        if line.contains("[FLog::SingleSurfaceApp] leaveUGCGameInternal") || line.contains("[FLog::Network] Time to disconnect replication data") {
            self.pending=None;
            return Some(Signal::Leave);
        }
        if let Some(c)=self.joining.captures(line) {
            self.pending=Some(Candidate{place:c[2].parse().ok()?,job:c[1].to_owned(),ip:c[3].parse().ok()?,seen:Instant::now()});
            return None;
        }
        let pending=self.pending.as_mut()?;
        if let Some(c)=self.relay.captures(line){
            if c[2].parse::<Ipv4Addr>().ok()?==pending.ip {pending.ip=c[1].parse().ok()?;}
        } else if let Some(c)=self.joined.captures(line){
            if c[1].parse::<Ipv4Addr>().ok()?==pending.ip && pending.seen.elapsed()<Duration::from_secs(120) {
                return self.pending.take().map(Signal::Join);
            }
        }
        None
    }
}

fn lookup(http:&Client,url:String)->Option<Value>{
    let r=http.get(url).send().ok()?.error_for_status().ok()?;
    serde_json::from_reader(r.take(256*1024)).ok()
}

fn title(http:&Client,place:u64)->Option<String>{
    let id=lookup(http,format!("https://apis.roblox.com/universes/v1/places/{place}/universe"))?["universeId"].as_u64()?;
    let info=lookup(http,format!("https://games.roblox.com/v1/games?universeIds={id}"))?;
    Some(info["data"][0]["name"].as_str()?.trim().chars().take(96).collect::<String>()).filter(|s|!s.is_empty())
}

fn region(http:&Client,ip:Ipv4Addr)->Option<String>{
    if ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_multicast() || ip.is_unspecified() || ip.is_broadcast() {return None;}
    let info=lookup(http,format!("https://ipwho.is/{ip}?fields=success,country,city"))?;
    if info["success"]!=true{return None;}
    let text=["city","country"].iter().filter_map(|&k|info[k].as_str()).filter(|s|!s.is_empty()).collect::<Vec<_>>().join(", ");
    (!text.is_empty()).then(||text.chars().take(80).collect())
}

fn publish(app:&AppHandle,game:Option<&RecentGame>,new:bool) {
    let _=app.emit("flowstrap:activity",ActivityEvent{active:game.is_some(), changed:new,
        title:game.map(|g|g.title.clone()).unwrap_or_default(),region:game.map(|g|g.region.clone()).unwrap_or_default()});
    let Some(game)=game else{return;};
    if let Err(e)=record(app,game,new){toast(app,&format!("更新最近游戏失败：{e}"));}
}

fn record(app:&AppHandle,game:&RecentGame,new:bool)->Result<(),String>{
    let state=app.state::<RuntimeState>();
    let _guard=lock(&state.config);
    let prefs=lock(&state.tracking);
    if prefs.since.is_none(){return Ok(());}
    let mut config=read_config(app)?;
    let mut games=recent_games_from_config(&config);
    // A metadata response must never recreate a record cleared while it was in flight.
    if !new && !games.iter().any(|g|g.id==game.id && g.time==game.time){return Ok(());}
    games.retain(|g|g.id!=game.id);
    games.insert(0,game.clone());
    games.truncate(24);
    config["recentGames"]=json!(games);
    write_config(app,&config)?;
    let _=app.emit("flowstrap:recent-games-updated",json!({"games":games}));
    Ok(())
}

struct Session {
    entry:RecentGame,
    job:String,
    started:i64,
    metadata:mpsc::Receiver<(Option<String>,Option<String>)>,
}

impl Session {
    fn begin(app:&AppHandle, joined:Candidate, http:Option<Client>, prefs:&Preferences)->Self {
        let Candidate{place,job,ip,..}=joined;
        let now=Utc::now();
        let entry=RecentGame{id:place.to_string(),title:format!("Place {place}"),time:now.to_rfc3339(),region:String::new(),letter:"R".into()};
        publish(app,Some(&entry),true);
        let (tx,metadata)=mpsc::channel();
        if let Some(http)=http {
            let app=app.clone();
            let request=prefs.clone();
            thread::spawn(move || {
                let name=title(&http,place);
                let current=lock(&app.state::<RuntimeState>().tracking).clone();
                let city=if request.location && current.location && request.since==current.since {region(&http,ip)}else{None};
                let _=tx.send((name,city));
            });
        }
        Self{entry,job,started:now.timestamp(),metadata}
    }

    fn tick(&mut self,app:&AppHandle,prefs:&Preferences,discord:&mut discord::Presence){
        if let Ok((name,city))=self.metadata.try_recv(){
            if let Some(name)=name {
                self.entry.letter=name.chars().take(1).collect();
                self.entry.title=name;
            }
            if prefs.location {self.entry.region=city.unwrap_or_default();}
            publish(app,Some(&self.entry),false);
        }
        if !prefs.location && !self.entry.region.is_empty(){
            self.entry.region.clear();
            publish(app,Some(&self.entry),false);
        }
        if let Some(id)=prefs.discord.as_deref(){
            let mut activity=json!({"details": self.entry.title, "timestamps":{"start":self.started}, "instance":false});
            if prefs.join {
                // Only decimal Place IDs and canonical GUIDs from a confirmed join reach this URL.
                let url=format!("https://www.roblox.com/games/start?placeId={}&gameInstanceId={}",self.entry.id,self.job);
                activity["buttons"]=json!([{"label":"加入 Roblox 体验","url":url}]);
            }
            if let Err(message)=discord.update(id,activity){toast(app,message);}
        } else {discord.clear();}
    }
}

fn watch(app:AppHandle){
    let state=app.state::<RuntimeState>();
    let http=Client::builder().https_only(true).redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4)).user_agent("Flowstrap/0.1").build().ok();
    let mut discord=discord::Presence::default();
    let mut root:Option<PathBuf>=None;
    let mut tail=Tail::default();
    let mut signals=Signals::new();
    let mut session:Option<Session>=None;
    let mut previous=None;
    let mut last_poll=Instant::now();
    loop {
        thread::sleep(Duration::from_millis(900));
        let prefs=lock(&state.tracking).clone();
        let preference_changed=prefs.since!=previous;
        if preference_changed {
            if session.take().is_some() {publish(&app,None,false);}
            discord.clear();
            previous=prefs.since;
            signals.pending=None;
            tail=Tail::default();
        }
        let next_root=roblox_root().map(|p|p.join("logs"));
        let root_changed=next_root!=root;
        if root_changed {
            if session.take().is_some(){discord.clear();publish(&app,None,false);}
            root=next_root;
            signals=Signals::new();
            tail=Tail::default();
        }
        let Some(root)=root.as_deref() else{continue;};
        let Some(since)=prefs.since else{continue;};

        // If tracking is enabled after Player already opened its log, bootstrap its current
        // confirmed join instead of waiting for the next game. This only reads the recent tail.
        if (preference_changed || root_changed) && running(Target::Player.exe()).is_ok_and(|ids|!ids.is_empty()) {
            if let Some(path)=Tail::newest(root,None) {
                if let Ok((_,bytes))=tail.read(path,8*1024*1024) {
                    let mut active=None;
                    for line in String::from_utf8_lossy(&bytes).lines() {
                        match signals.parse(line,SystemTime::UNIX_EPOCH) {
                            Some(Signal::Join(candidate))=>active=Some(candidate),
                            Some(Signal::Leave)=>active=None,
                            None=>{}
                        }
                    }
                    if let Some(candidate)=active {session=Some(Session::begin(&app,candidate,http.clone(),&prefs));}
                }
            }
        }

        if let Some((rotated,bytes))=Tail::newest(root,Some(since)).and_then(|p|tail.read(p,1024*1024).ok()) {
            if rotated {
                signals.pending=None;
                if session.take().is_some(){discord.clear();publish(&app,None,false);}
            }
            for line in String::from_utf8_lossy(&bytes).lines() {
                match signals.parse(line,since){
                    Some(Signal::Join(candidate))=>session=Some(Session::begin(&app,candidate,http.clone(),&prefs)),
                    Some(Signal::Leave)=>{
                        if session.take().is_some(){discord.clear();publish(&app,None,false);}
                    }
                    None=>{}
                }
            }
        }
        // Crash/forced exit can leave the log without a disconnect record.
        if session.is_some() && last_poll.elapsed()>Duration::from_secs(5) {
            last_poll=Instant::now();
            if running(Target::Player.exe()).is_ok_and(|ids|ids.is_empty()) || !tail.path.is_file() {
                session=None;
                discord.clear();
                publish(&app,None,false);
            }
        }
        if let Some(game)=session.as_mut(){game.tick(&app,&prefs,&mut discord);}
    }
}
