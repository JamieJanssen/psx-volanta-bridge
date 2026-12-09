//! Native macOS AppKit controller and Volanta TCP bridge.
use super::{State, Event, Rates, tcp, send, configuration, aircraft, VOLANTA_PORT, SEND_INTERVAL, VERSION};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    error::Error,
    ffi::{CStr, CString, c_char, c_int},
    io::{Read, Write, ErrorKind},
    net::TcpStream,
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn psx_defaults_json() -> *mut c_char;
    fn psx_store_defaults_json(value: *const c_char);
    fn psx_free_c_string(value: *mut c_char);
    fn psx_lock_instance() -> c_int;
    fn psx_notify_existing();
    fn psx_run_app(minimized:c_int, debug:c_int, headless:c_int, initial_update:*const c_char);
}
#[derive(Clone, PartialEq)]
pub(super) struct Config {
    pub host:String, pub port:u16, pub volanta_host:String, pub auto_start_volanta:bool,
    pub minimized:bool, pub updates:bool, pub skipped:String
}
impl Default for Config {
    fn default()->Self {Self{host:"127.0.0.1".into(),port:10747,volanta_host:"127.0.0.1".into(),
        auto_start_volanta:false,minimized:false,updates:true,skipped:String::new()}}
}
pub(super) type Shared=Arc<Mutex<Model>>;
pub(super) struct Model {
    pub config:Config, pub psx:bool, pub volanta:bool,
    pub psx_status:String, pub volanta_status:String,
    pub rx:f64,pub tx:f64,pub flight:[String;10],
    pub logs:VecDeque<String>,pub debug:bool
}
impl Model {
    fn new(config:Config,debug:bool)->Self {
        Self{config,psx:false,volanta:false,psx_status:"Connecting".into(),volanta_status:"Connecting".into(),
            rx:0.,tx:0.,flight:std::array::from_fn(|_|"—".into()),logs:VecDeque::new(),debug}
    }
}
fn log(shared:&Shared,msg:String){
    let mut m=shared.lock().unwrap();
    if m.logs.len()>=400{m.logs.pop_front();}
    if m.debug||!msg.contains("Connection retry"){m.logs.push_back(msg);}
}
fn flight(s:&State)->[String;10] {
    [
        if s.registration.is_empty(){"—".into()}else{s.registration.clone()},
        s.lat.map(|v|format!("{v:.6}°")).unwrap_or("—".into()),
        s.lon.map(|v|format!("{v:.6}°")).unwrap_or("—".into()),
        s.alt.map(|v|format!("{v:.0} ft")).unwrap_or("—".into()),
        format!("{:.0} ft",s.agl),
        format!("{:.0}°",s.hdg),
        format!("{:.0} kt",s.gs),
        if s.engines{"Running".into()}else{"Stopped".into()},
        s.squawk.clone(),
        if s.landing_rate==0{"—".into()}else{format!("{} fpm",s.landing_rate)},
    ]
}
fn try_start_volanta(host:&str){
    if host!="localhost"&&host!="127.0.0.1"{return}
    if tcp(host,VOLANTA_PORT).is_ok(){return}
    let _=std::process::Command::new("/usr/bin/open").args(["-a","Volanta"]).spawn();
}
fn worker(shared:Shared){
    let mut psx:Option<TcpStream>=None;
    let mut volanta:Option<TcpStream>=None;
    let mut state=State::default();
    let mut buffer=Vec::<u8>::new();
    let mut rates=Rates::new();
    let mut last_position=Instant::now()-SEND_INTERVAL;
    let mut last_psx=Instant::now();
    let mut last_retry=Instant::now()-Duration::from_secs(10);
    let mut last_launch=Instant::now()-Duration::from_secs(30);
    let mut config=shared.lock().unwrap().config.clone();
    loop {
        let updated=shared.lock().unwrap().config.clone();
        if updated.host!=config.host || updated.port!=config.port {
            psx=None;state=State::default();buffer.clear();
        }
        if updated.volanta_host!=config.volanta_host {volanta=None;}
        // Enabling auto-start takes effect immediately, even after a previous disabled session.
        if updated.auto_start_volanta && !config.auto_start_volanta {
            last_launch=Instant::now()-Duration::from_secs(30);
        }
        config=updated;
        if psx.is_none() && last_retry.elapsed()>=Duration::from_secs(2) {
            last_retry=Instant::now();
            match tcp(&config.host,config.port){
                Ok(mut s)=>{
                    if s.write_all(b"clientName=PSX Volanta Bridge\ndemand=Qi271\ndemand=Qi219\ndemand=Qs483\ndemand=Qs481\ndemand=Qs118\ndemand=Qs488\n").is_ok(){
                        psx=Some(s);last_psx=Instant::now();
                        log(&shared,"[PSX] Connected".into());
                    }
                },
                Err(e)=>{log(&shared,format!("[PSX] Connection retry: {e}"))}
            }
        }
        if config.auto_start_volanta && volanta.is_none() && last_launch.elapsed()>=Duration::from_secs(15){
            last_launch=Instant::now();
            try_start_volanta(&config.volanta_host);
        }
        if volanta.is_none() && last_retry.elapsed()>=Duration::from_millis(100) {
            if let Ok(mut s)=tcp(&config.volanta_host,VOLANTA_PORT) {
                if send(&mut s,&configuration()).is_ok() {
                    if !state.registration.is_empty(){let _=send(&mut s,&aircraft(&state.registration));}
                    volanta=Some(s);
                    log(&shared,"[Volanta] Connected".into());
                }
            }
        }
        let mut pending=Vec::new();
        if let Some(s)=psx.as_mut(){
            let mut chunk=[0u8;8192];
            match s.read(&mut chunk){
                Ok(0)=>{psx=None},
                Ok(n)=>{
                    last_psx=Instant::now();
                    buffer.extend_from_slice(&chunk[..n]);
                    while let Some(i)=buffer.iter().position(|b|*b==b'\n'){
                        let line=String::from_utf8_lossy(&buffer[..i]).trim().to_string();
                        match state.parse(&line){
                            Event::Position=>rates.rx.push_back(Instant::now()),
                            Event::Aircraft=>pending.push(aircraft(&state.registration)),
                            Event::Landing=>if let Some(e)=state.landing(){pending.push(e)},
                            Event::None=>{}
                        }
                        buffer.drain(..=i);
                    }
                    if buffer.len()>1024*1024 {buffer.clear();psx=None;}
                },
                Err(e) if matches!(e.kind(),ErrorKind::WouldBlock|ErrorKind::TimedOut)=>{},
                Err(_)=>{psx=None}
            }
            if last_psx.elapsed()>Duration::from_secs(30){psx=None;}
        }
        if psx.is_none(){state=State::default();buffer.clear();}
        if let Some(v)=volanta.as_mut(){
            if last_position.elapsed()>=SEND_INTERVAL {
                if let Some(data)=state.position(){pending.push(data);last_position=Instant::now();}
            }
            let debug=shared.lock().unwrap().debug;
            let mut lost=false;
            for message in pending {
                match send(v,&message) {
                    Err(e)=>{
                        log(&shared,format!("[Volanta] Write failed: {e}"));
                        lost=true;
                        break;
                    },
                    Ok(())=>{
                        rates.tx.push_back(Instant::now());
                        if debug {
                            if message["name"]=="POSITION_UPDATE" {
                                let d=&message["data"];
                                log(&shared,format!("[Volanta TX] POSITION_UPDATE lat={} lon={} alt={} gs={}",
                                    d["latitude"],d["longitude"],d["altitudeAmsl"],d["groundSpeed"]));
                            } else {
                                log(&shared,format!("[Volanta TX] {}",message["name"]));
                            }
                        }
                    }
                }
            }
            // TCP write success is not an acknowledgement from Volanta.
            // Drain the server's responses and detect a closed socket rather
            // than continuing to report Connected on a stale connection.
            if !lost {
                let mut reply=[0u8;4096];
                match v.read(&mut reply) {
                    Ok(0)=>{
                        log(&shared,"[Volanta] Connection closed by Volanta".into());
                        lost=true;
                    },
                    Ok(n)=>{
                        if debug {
                            let message=String::from_utf8_lossy(&reply[..n]);
                            log(&shared,format!("[Volanta RX] {}",message.trim().chars().take(2000).collect::<String>()));
                        }
                    },
                    Err(e) if matches!(e.kind(),ErrorKind::WouldBlock|ErrorKind::TimedOut)=>{},
                    Err(e)=>{
                        log(&shared,format!("[Volanta] Read failed: {e}"));
                        lost=true;
                    }
                }
            }
            if lost {volanta=None;}
        }
        let (rx,tx)=rates.sample();
        let mut m=shared.lock().unwrap();
        m.psx=psx.is_some();m.volanta=volanta.is_some();
        m.psx_status=if m.psx{"Connected"}else{"Reconnecting"}.into();
        m.volanta_status=if m.volanta{"Connected"}else{"Reconnecting"}.into();
        m.rx=rx;m.tx=tx;m.flight=flight(&state);
        drop(m);
        thread::sleep(Duration::from_millis(100));
    }
}

struct Context {shared:Shared,updater:psx_updater::Checker}
static CTX:OnceLock<Mutex<Context>>=OnceLock::new();
fn ctx()->&'static Mutex<Context>{CTX.get().expect("macOS context")}
fn update_config()->psx_updater::Config {
    psx_updater::Config{repository:"JamieJanssen/psx-volanta-bridge",
        version:VERSION,asset:"PSX-Volanta-Bridge-macOS-arm64.zip"}
}
fn valid_host(s:&str)->bool{!s.trim().is_empty()&&!s.contains(['\r','\n','\0'])}
fn read_defaults()->Config{
    let mut c=Config::default();
    let v=unsafe{
        let p=psx_defaults_json();if p.is_null(){return c}
        let v=serde_json::from_slice::<Value>(CStr::from_ptr(p).to_bytes()).unwrap_or(Value::Null);
        psx_free_c_string(p);v
    };
    if let Some(x)=v["host"].as_str().filter(|x|valid_host(x)){c.host=x.into()}
    if let Some(x)=v["port"].as_u64().and_then(|x|u16::try_from(x).ok()).filter(|x|*x!=0){c.port=x}
    if let Some(x)=v["volanta_host"].as_str().filter(|x|valid_host(x)){c.volanta_host=x.into()}
    if let Some(x)=v["auto_start_volanta"].as_bool(){c.auto_start_volanta=x}
    if let Some(x)=v["minimized"].as_bool(){c.minimized=x}
    if let Some(x)=v["updates"].as_bool(){c.updates=x}
    if let Some(x)=v["skipped"].as_str(){c.skipped=x.into()}
    c
}
fn config_json(c:&Config)->Value {
    json!({"host":c.host,"port":c.port,"volanta_host":c.volanta_host,
        "auto_start_volanta":c.auto_start_volanta,"minimized":c.minimized,
        "updates":c.updates,"skipped":c.skipped})
}
fn store(c:&Config) {
    if let Ok(s)=CString::new(config_json(c).to_string()) {
        unsafe{psx_store_defaults_json(s.as_ptr());}
    }
}
fn text(s:String)->*mut c_char{CString::new(s.replace('\0',"")).unwrap().into_raw()}
fn out(v:Value)->*mut c_char{text(v.to_string())}
#[no_mangle]
pub extern "C" fn psx_string_free(p:*mut c_char){if !p.is_null(){unsafe{drop(CString::from_raw(p))}}}
#[no_mangle]
pub extern "C" fn psx_version()->*mut c_char{text(VERSION.into())}
#[no_mangle]
pub extern "C" fn psx_settings_json()->*mut c_char{
    let x=ctx().lock().unwrap();let m=x.shared.lock().unwrap();out(config_json(&m.config))
}
#[no_mangle]
pub extern "C" fn psx_factory_settings_json()->*mut c_char{out(config_json(&Config::default()))}
#[no_mangle]
pub extern "C" fn psx_snapshot_json()->*mut c_char {
    let x=ctx().lock().unwrap();let m=x.shared.lock().unwrap();
    out(json!({"psx":m.psx,"psx_status":m.psx_status,"volanta":m.volanta,
        "volanta_status":m.volanta_status,"rx":m.rx,"tx":m.tx,
        "flight":m.flight,"logs":if m.debug{m.logs.iter().cloned().collect::<Vec<_>>().join("\n")}else{String::new()}}))
}
#[no_mangle]
pub extern "C" fn psx_set_debug(enabled:c_int){ctx().lock().unwrap().shared.lock().unwrap().debug=enabled!=0;}
#[no_mangle]
pub extern "C" fn psx_apply_settings(value:*const c_char)->*mut c_char{
    if value.is_null(){return text("Invalid settings".into())}
    let Ok(v)=serde_json::from_slice::<Value>(unsafe{CStr::from_ptr(value).to_bytes()})
        else{return text("Invalid settings".into())};
    let host=v["host"].as_str().unwrap_or("").trim();
    let volanta_host=v["volanta_host"].as_str().unwrap_or("").trim();
    let port=v["port"].as_str().and_then(|x|x.trim().parse::<u16>().ok()).filter(|x|*x!=0);
    let (Some(port),Some(minimized),Some(updates),Some(auto_start))=
        (port,v["minimized"].as_bool(),v["updates"].as_bool(),v["auto_start_volanta"].as_bool())
        else{return text("Enter valid connection settings.".into())};
    if !valid_host(host)||!valid_host(volanta_host){return text("Enter valid PSX and Volanta hosts.".into())}
    let mut x=ctx().lock().unwrap();
    let mut c=x.shared.lock().unwrap().config.clone();
    c.host=host.into();c.port=port;c.volanta_host=volanta_host.into();
    c.auto_start_volanta=auto_start;c.minimized=minimized;c.updates=updates;
    store(&c);x.shared.lock().unwrap().config=c;
    x.updater.set_enabled(updates,update_config());
    text(String::new())
}
#[no_mangle]
pub extern "C" fn psx_poll_update()->*mut c_char{
    let mut x=ctx().lock().unwrap();
    if let Some(result)=x.updater.poll(update_config()){
        match result {
            Ok(Some(u))=>{
                let m=x.shared.lock().unwrap();
                if m.config.updates&&m.config.skipped!=u.version.to_string() {
                    return out(json!({"version":u.version.to_string(),"url":u.url}))
                }
            },
            Err(e)=>{
                if x.shared.lock().unwrap().debug{log(&x.shared,format!("[Updater] {e}"))}
            },
            _=>{}
        }
    }
    std::ptr::null_mut()
}
#[no_mangle]
pub extern "C" fn psx_skip_update(version:*const c_char){
    if version.is_null(){return}
    let v=unsafe{CStr::from_ptr(version)}.to_string_lossy().into_owned();
    let x=ctx().lock().unwrap();
    let mut disk=read_defaults();disk.skipped=v.clone();store(&disk);
    x.shared.lock().unwrap().config.skipped=v;
}
pub(super) fn main()->Result<(),Box<dyn Error>>{
    let mut c=read_defaults();let mut headless=false;let mut debug=false;
    let mut args=std::env::args().skip(1);
    while let Some(arg)=args.next(){match arg.as_str(){
        "--headless"=>headless=true,"--debug"=>debug=true,
        "--help"|"-h"=>{println!("PSX Volanta Bridge {VERSION}\n--headless --debug -ip HOST -port PORT --volanta-host HOST");return Ok(())},
        "-ip"|"--ip"=>c.host=args.next().ok_or("Missing host")?,
        "-port"|"--port"=>c.port=args.next().ok_or("Missing port")?.parse()?,
        "--volanta-host"=>c.volanta_host=args.next().ok_or("Missing Volanta host")?,
        _ if arg.starts_with("-psn_")=>{},
        _=>return Err(format!("Unknown argument: {arg}").into())
    }}
    if !valid_host(&c.host)||!valid_host(&c.volanta_host)||c.port==0{return Err("Invalid configuration".into())}
    match unsafe{psx_lock_instance()}{
        1=>{},0=>{if !headless{unsafe{psx_notify_existing()}}return Ok(())},
        _=>return Err("Could not acquire macOS instance lock".into())
    }
    let shared=Arc::new(Mutex::new(Model::new(c.clone(),debug&&!headless)));
    if headless&&!c.updates{worker(shared);return Ok(())}
    let mut updater=psx_updater::Checker::default();
    updater.set_enabled(c.updates,update_config());
    CTX.set(Mutex::new(Context{shared:shared.clone(),updater}))
        .map_err(|_|"Context already initialized")?;
    thread::spawn(move||worker(shared));
    if headless{
        let deadline=Instant::now()+Duration::from_secs(5);
        let pending=loop{
            let result=psx_poll_update();
            if !result.is_null()||Instant::now()>=deadline{break result}
            thread::sleep(Duration::from_millis(100));
        };
        if !pending.is_null(){
            unsafe{psx_run_app(1,0,1,pending);psx_string_free(pending);}
        }
        loop{thread::park();}
    }
    unsafe{psx_run_app(c.minimized as c_int,debug as c_int,0,std::ptr::null())}
    Ok(())
}
