#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod gui;
#[cfg(target_os = "macos")]
mod macos;

use serde_json::{json, Value};
use std::io::Write;
#[cfg(windows)]
use std::io::{Read, ErrorKind};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};
#[cfg(windows)]
use std::thread;
use std::collections::VecDeque;
use std::f64::consts::PI;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const VOLANTA_PORT: u16 = 6746;
// 2 Hz to Volanta; PSX positions are received at approximately 5 Hz.
const SEND_INTERVAL: Duration = Duration::from_millis(500);

fn degrees(n: f64) -> f64 { n * 180.0 / PI }
fn tcp(host: &str, port: u16) -> std::io::Result<TcpStream> {
    let addr = (host,port).to_socket_addrs()?.next().ok_or_else(||std::io::Error::other("Host not found"))?;
    let s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    s.set_read_timeout(Some(Duration::from_millis(100)))?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    Ok(s)
}
fn send(s: &mut TcpStream, data: &Value) -> std::io::Result<()> {
    s.write_all(data.to_string().as_bytes())?;
    s.write_all(b"\n")
}
fn aircraft(reg: &str)->Value {
    json!({"type":"STREAM","name":"AIRCRAFT_UPDATE","data":{"title":"B744","type":"B744","model":"B744","registration":reg}})
}
fn configuration()->Value {json!({"data":{},"name":"GET_CONFIGURATION","type":"MESSAGE","seq_id":0})}
#[derive(Clone)]
struct State {
    lat: Option<f64>, lon: Option<f64>, alt: Option<f64>, agl:f64, hdg:f64,
    pitch:f64, bank:f64, gs:f64, vs:f64, squawk:String,
    wind_dir:i32,wind_speed:i32,engines:bool,on_ground:bool,
    registration:String, landing_rate:i32,landing_armed:bool,landing_sent:bool,
    previous_alt:Option<(f64,Instant)>,
}
impl Default for State {
    fn default()->Self {Self{lat:None,lon:None,alt:None,agl:0.,hdg:0.,pitch:0.,bank:0.,gs:0.,vs:0.,squawk:"0000".into(),wind_dir:0,wind_speed:0,engines:false,on_ground:true,registration:String::new(),landing_rate:0,landing_armed:false,landing_sent:false,previous_alt:None}}
}
enum Event {Position, Aircraft, Landing, None}
impl State {
    fn parse(&mut self, line:&str)->Event {
        if let Some(raw)=line.strip_prefix("Qs121=") {
            let v:Vec<_>=raw.split(';').collect();
            if v.len()<7{return Event::None}
            let parsed = (||{
                let numbers:Vec<f64>=v[..7].iter().map(|x|x.parse::<f64>()).collect::<Result<_,_>>().ok()?;
                if numbers.iter().any(|x|!x.is_finite()){return None}
                Some(numbers)
            })();
            if let Some(v)=parsed {
                let alt=v[3]/1000.;
                let now=Instant::now();
                if let Some((prev,t))=self.previous_alt {
                    let dt=now.duration_since(t).as_secs_f64();
                    if dt>0.05 {
                        self.vs=(alt-prev)*60./dt;
                        if self.vs.abs()<10. {self.vs=0.;}
                    }
                }
                self.previous_alt=Some((alt,now));
                self.pitch=degrees(v[0]/100000.);
                self.bank=degrees(v[1]/100000.);
                self.hdg=degrees(v[2]).rem_euclid(360.);
                self.lat=Some(degrees(v[5]));
                self.lon=Some(degrees(v[6]));
                self.alt=Some(alt);
                return Event::Position
            }
        } else if let Some(raw)=line.strip_prefix("Qi271=") {
            if let Ok(v)=raw.parse::<f64>() {if v.is_finite(){self.gs=v;}}
        } else if let Some(raw)=line.strip_prefix("Qi219=") {
            if let Ok(v)=raw.parse::<f64>(){
                if v.is_finite(){
                    self.agl=v.max(0.);
                    self.on_ground=self.agl<=10.;
                    if self.agl>50. {self.landing_armed=true;self.landing_sent=false;}
                }
            }
        } else if let Some(raw)=line.strip_prefix("Qs118=") {
            if raw.len()>=4 && raw.as_bytes()[..4].iter().all(|b|b.is_ascii_digit()) {
                self.squawk=raw[..4].into();
            }
        } else if let Some(raw)=line.strip_prefix("Qs483=") {
            let v:Vec<_>=raw.split(';').collect();
            if v.len()>=5 {
                if let Ok(d)=v[3].parse(){self.wind_dir=d;}
                if let Ok(s)=v[4].parse(){self.wind_speed=s;}
            }
        } else if let Some(raw)=line.strip_prefix("Qs481=") {
            if raw.starts_with("LLLL"){self.engines=true;}
            else if raw.starts_with("xxxx"){self.engines=false;}
        } else if let Some(raw)=line.strip_prefix("Qs0=") {
            let value=raw.trim();
            if !value.is_empty() && value!=self.registration {
                self.registration=value.into();
                return Event::Aircraft
            }
        } else if let Some(raw)=line.strip_prefix("Qs488=") {
            let v:Vec<_>=raw.split(';').collect();
            if v.len()>=3 {
                if let Ok(rate)=v[2].parse::<i32>(){
                    self.landing_rate=-rate.abs();
                    if rate!=0 && self.landing_armed && !self.landing_sent && self.lat.is_some(){
                        self.landing_sent=true;self.landing_armed=false;return Event::Landing
                    }
                }
            }
        }
        Event::None
    }
    fn position(&self)->Option<Value> {
        Some(json!({"type":"STREAM","name":"POSITION_UPDATE","data":{
            "latitude":(self.lat?*1_000_000.0).round()/1_000_000.0,
            "longitude":(self.lon?*1_000_000.0).round()/1_000_000.0,
            "altitudeAmsl":self.alt?,"altitudeAgl":self.agl,
            "headingTrue":self.hdg,"groundSpeed":self.gs,"verticalSpeed":self.vs,
            "transponder":self.squawk,"pitch":self.pitch,"bank":self.bank,
            "onGround":self.on_ground,"slew":false,"inReplayMode":false,
            "paused":false,"enginesRunning":self.engines,
            "simAbbreviation":"msfs","simVersion":"1.39.9.0"
        }}))
    }
    fn landing(&self)->Option<Value> {
        Some(json!({"type":"STREAM","name":"EVENT_LANDING","data":{
            "landing_rate":self.landing_rate,"gforce":1.0,"pitch":self.pitch,
            "roll":self.bank,"ground_speed":self.gs,"latitude":self.lat?,
            "longitude":self.lon?,"heading":self.hdg,
            "wind_heading":self.wind_dir,"wind_speed":self.wind_speed
        }}))
    }
}
struct Rates { rx:VecDeque<Instant>, tx:VecDeque<Instant> }
impl Rates {
    fn new()->Self{Self{rx:VecDeque::new(),tx:VecDeque::new()}}
    fn sample(&mut self)->(f64,f64) {
        let now=Instant::now();
        for q in [&mut self.rx,&mut self.tx] {
            while q.front().is_some_and(|t|now.duration_since(*t)>=Duration::from_secs(5)){q.pop_front();}
        }
        (self.rx.len() as f64/5.,self.tx.len() as f64/5.)
    }
}
#[cfg(windows)]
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
        if s.landing_rate==0 {"—".into()}else{format!("{} fpm",s.landing_rate)},
    ]
}
#[cfg(windows)]
fn try_start_volanta(host:&str) {
    if host!="127.0.0.1" && host!="localhost" {return;}
    if tcp(host,VOLANTA_PORT).is_ok(){return}
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let hkcu=RegKey::predef(HKEY_CURRENT_USER);
    let path=r"Software\Microsoft\Windows\CurrentVersion\Uninstall\796ea1b6-958a-57f0-828f-ddc0351d9ae7";
    if let Ok(key)=hkcu.open_subkey(path){
        let uninstall:Result<String,_>=key.get_value("UninstallString");
        if let Ok(uninstall)=uninstall{
            let raw=uninstall.trim().trim_matches('"');
            if let Some(base)=raw.split("Uninstall Volanta.exe").next(){
                let exe=std::path::Path::new(base.trim().trim_matches('"')).join("Volanta.exe");
                if exe.is_file(){let _=std::process::Command::new(exe).spawn();}
            }
        }
    }
}
#[cfg(windows)]
fn worker(shared:gui::Shared){
    use gui::log;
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
            for message in pending {
                let debug=shared.lock().unwrap().debug;
                if let Err(e)=send(v,&message){
                    log(&shared,format!("[Volanta] Disconnected: {e}"));
                    volanta=None;break;
                } else {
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
#[cfg(windows)]
fn main(){ if let Err(e)=gui::main(){gui::fatal(&e.to_string());} }
#[cfg(target_os = "macos")]
fn main(){ if let Err(e)=macos::main(){eprintln!("PSX Volanta Bridge: {e}");} }
#[cfg(not(any(windows, target_os = "macos")))]
fn main() {eprintln!("PSX Volanta Bridge {}: this build targets Windows or macOS.",VERSION);}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn parses_position() {
        let mut s=State::default();
        assert!(matches!(s.parse("Qs121=0;0;0;1500000;300000;0;0"),Event::Position));
        assert_eq!(s.alt,Some(1500.));
        assert_eq!(s.lat,Some(0.));
    }
    #[test] fn landing_is_armed_by_agl(){
        let mut s=State::default();
        s.parse("Qs121=0;0;0;1500000;300000;0;0");
        s.parse("Qi219=100");
        assert!(matches!(s.parse("Qs488=0;0;420"),Event::Landing));
        assert!(!matches!(s.parse("Qs488=0;0;420"),Event::Landing));
    }
}
