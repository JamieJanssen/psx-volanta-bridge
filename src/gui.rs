use super::VERSION;
use std::{sync::{Arc, Mutex}, collections::VecDeque, path::PathBuf, io::ErrorKind, time::Duration, thread, ptr::{null, null_mut}, mem::{size_of, zeroed}};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW}, UI::{WindowsAndMessaging::*, Shell::*}};

const CLASS: &str = "JamieJets.PSXVolantaBridge.Window";
const WM_TRAY: u32 = WM_APP + 1;
const WM_SHOW: u32 = WM_APP + 2;
const SETTINGS: u16 = 101;
const DEBUG: u16 = 102;
const ABOUT: u16 = 103;
const EXIT: u16 = 104;
const SAVE: u16 = 105;
const CANCEL: u16 = 106;
const SHOW: u16 = 107;
const DEFAULTS: u16 = 108;
const UPDATE_DOWNLOAD:u16=109;
const UPDATE_LATER:u16=110;
const UPDATE_SKIP:u16=111;
fn update_config()->psx_updater::Config{psx_updater::Config{repository:"JamieJanssen/psx-volanta-bridge",version:env!("CARGO_PKG_VERSION"),asset:"PSX-Volanta-Bridge-Windows-x64.exe"}}
const GREEN: u32 = 0x0078c854;
const ORANGE: u32 = 0x004ba8e7;
const BG: u32 = 0x001c1917;
const TEXT: u32 = 0x00f5f3f2;
const MUTED: u32 = 0x00a59c96;
fn w(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
#[derive(Clone,PartialEq)]
pub(super) struct Config {pub(super) host:String,pub(super) port:u16,pub(super) volanta_host:String,pub(super) auto_start_volanta:bool,pub(super) minimized:bool,pub(super) updates:bool,pub(super) skipped:String,pub(super) x:Option<i32>,pub(super) y:Option<i32>}
impl Default for Config {fn default()->Self{Self{host:"127.0.0.1".into(),port:10747,volanta_host:"127.0.0.1".into(),auto_start_volanta:false,minimized:false,updates:true,skipped:String::new(),x:None,y:None}}}
fn ini()->PathBuf {
    std::env::current_exe().unwrap_or_else(|_|PathBuf::from("PSX-Volanta-Bridge.exe")).with_file_name("PSX-Volanta-Bridge.ini")
}
fn read_ini()->std::io::Result<String> {
    let path=ini();
    match std::fs::read_to_string(&path) {
        Err(e) if e.kind()==ErrorKind::NotFound=>{
            for name in ["PSX-Volanta-Bridge-Windows-x64.ini","psx_volanta_bridge.ini","psx_volanta.ini"] {
                let legacy=path.with_file_name(name);
                if let Ok(contents)=std::fs::read_to_string(&legacy) {
                    // Preserve existing settings even if migration fails (e.g. read-only directory).
                    let _=std::fs::rename(&legacy,&path);
                    return Ok(contents);
                }
            }
            Err(e)
        },
        result=>result
    }
}
fn load()->Config {
    let mut c=Config::default();
    let mut section=String::new();
    if let Ok(s)=read_ini() {
        for line in s.lines() {
            let line=line.trim();
            if line.starts_with('[')&&line.ends_with(']'){
                section=line[1..line.len()-1].to_ascii_lowercase();
                continue;
            }
            if let Some((k,v))=line.split_once('='){
                let v=v.trim();let key=k.trim().to_ascii_lowercase();
                match (section.as_str(),key.as_str()){
                    ("psx","host") if !v.is_empty()=>c.host=v.into(),
                    ("psx","port")=>if let Ok(n)=v.parse::<u16>(){if n!=0{c.port=n}},
                    ("volanta","host"|"volanta_host") if !v.is_empty()=>c.volanta_host=v.into(),
                    ("volanta","startautomatically")=>c.auto_start_volanta=matches!(v.to_ascii_lowercase().as_str(),"true"|"1"),
                    ("window","start_minimized")=>c.minimized=matches!(v,"true"|"1"),
                    ("updater","checkforupdates")=>c.updates=!matches!(v.to_ascii_lowercase().as_str(),"false"|"0"),
                    ("updater","skipversion")=>c.skipped=v.into(),
                    ("window","x")=>c.x=v.parse().ok(),
                    ("window","y")=>c.y=v.parse().ok(),
                    _=>{}
                }
            }
        }
    }
    c
}
fn save(c:&Config)->std::io::Result<()>{
    std::fs::write(ini(),format!("[PSX]\nhost={}\nport={}\n\n[VOLANTA]\nhost={}\nStartAutomatically={}\n\n[Window]\nstart_minimized={}\nx={}\ny={}\n\n[Updater]\nCheckForUpdates={}\nSkipVersion={}\n",c.host,c.port,c.volanta_host,c.auto_start_volanta,c.minimized,c.x.map(|n|n.to_string()).unwrap_or_default(),c.y.map(|n|n.to_string()).unwrap_or_default(),c.updates,c.skipped))
}
pub(super) type Shared=Arc<Mutex<Model>>;
pub(super) struct Model {
    pub(super) config:Config, pub(super) psx:bool, pub(super) volanta:bool,
    pub(super) psx_status:String, pub(super) volanta_status:String,
    pub(super) rx:f64, pub(super) tx:f64,
    pub(super) flight:[String;10], pub(super) logs:VecDeque<String>,
    pub(super) debug:bool
}
impl Model {
    fn new(config:Config,debug:bool)->Self{
        Self{config,psx:false,volanta:false,psx_status:"Connecting".into(),volanta_status:"Connecting".into(),
            rx:0.,tx:0.,flight:std::array::from_fn(|_|"—".into()),logs:VecDeque::new(),debug}
    }
}
pub(super) fn log(shared:&Shared,msg:String){
    let mut m=shared.lock().unwrap();
    if m.logs.len()>=400{m.logs.pop_front();}
    if m.debug || !msg.contains("Connection retry"){m.logs.push_back(msg);}
}
struct App{shared:Shared,hwnd:HWND,tray:bool,hidden:bool,badge:Option<bool>,taskbar:u32,font:HFONT,big:HFONT,settings:HWND,debug:HWND,edit:[HWND;6],updater:psx_updater::Checker,headless:bool,update_dialog:HWND,update:Option<psx_updater::Update>,debug_edit:HWND,debug_text:String,display_cache:Option<DisplaySnapshot>,position_dirty:bool}
#[derive(PartialEq)]
struct DisplaySnapshot {
    psx_status:String, volanta_status:String, psx:bool, connected:bool,
    rx:String, tx:String, flight:[String;10],
}
impl App {
    fn snapshot(&self)->DisplaySnapshot {
        let m=self.shared.lock().unwrap();
        DisplaySnapshot{psx_status:m.psx_status.clone(),volanta_status:m.volanta_status.clone(),
            psx:m.psx,connected:m.volanta,rx:format!("{:.1}",m.rx),tx:format!("{:.1}",m.tx),
            flight:m.flight.clone()}
    }
}
unsafe fn child(parent:HWND,class:&str,label:&str,id:u16,x:i32,y:i32,width:i32,height:i32,style:u32,font:HFONT)->HWND{
    let h=CreateWindowExW(0,w(class).as_ptr(),w(label).as_ptr(),WS_CHILD|WS_VISIBLE|style,x,y,width,height,parent,id as usize as HMENU,GetModuleHandleW(null()),null());
    SendMessageW(h,WM_SETFONT,font as usize,1);h
}
unsafe fn msg(hwnd:HWND,text:&str){MessageBoxW(hwnd,w(text).as_ptr(),w("PSX Volanta Bridge").as_ptr(),MB_OK|MB_ICONINFORMATION);}
pub(super) fn fatal(text:&str){unsafe{msg(0,text)}}
unsafe fn font(size:i32,bold:bool)->HFONT{CreateFontW(-size,0,0,0,if bold{700}else{400},0,0,0,DEFAULT_CHARSET as u32,OUT_DEFAULT_PRECIS as u32,CLIP_DEFAULT_PRECIS as u32,CLEARTYPE_QUALITY as u32,0,w("Segoe UI").as_ptr())}
unsafe fn draw(hdc:HDC,font:HFONT,x:i32,y:i32,width:i32,height:i32,text:&str,color:u32){
    let old=SelectObject(hdc,font);SetBkMode(hdc,TRANSPARENT as i32);SetTextColor(hdc,color);
    let mut r=RECT{left:x,top:y,right:x+width,bottom:y+height};let t=w(text);
    DrawTextW(hdc,t.as_ptr(),(t.len()-1) as i32,&mut r,DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
    SelectObject(hdc,old);
}
unsafe fn fill(hdc:HDC,r:&RECT,color:u32){let b=CreateSolidBrush(color);FillRect(hdc,r,b);DeleteObject(b);}
unsafe fn paint(app:&App){
    let mut ps:PAINTSTRUCT=zeroed();let dc=BeginPaint(app.hwnd,&mut ps);let mut r:RECT=zeroed();GetClientRect(app.hwnd,&mut r);
    // Off-screen painting avoids flicker while telemetry is refreshed.
    let mem=CreateCompatibleDC(dc);let bitmap=CreateCompatibleBitmap(dc,r.right.max(1),r.bottom.max(1));let old=SelectObject(mem,bitmap);
    fill(mem,&r,BG);
    let m=app.shared.lock().unwrap();let link=m.volanta_status.clone();let connected=m.volanta;
    draw(mem,app.font,20,12,74,26,"PSX",TEXT);draw(mem,app.font,102,12,265,26,&m.psx_status,if m.psx{GREEN}else{ORANGE});
    draw(mem,app.font,380,12,120,26,&format!("RX {:.1} Hz",m.rx),MUTED);
    draw(mem,app.font,20,42,74,26,"Volanta",TEXT);draw(mem,app.font,102,42,265,26,&link,if connected{GREEN}else{ORANGE});
    draw(mem,app.font,380,42,120,26,&format!("TX {:.1} Hz",m.tx),MUTED);
    fill(mem,&RECT{left:20,top:82,right:490,bottom:83},0x00403b35);
    draw(mem,app.font,20,91,460,24,"LIVE FLIGHT DATA",MUTED);
    let labels=["Registration","Latitude","Longitude","Altitude MSL","Altitude AGL","True HDG","Ground Speed","Engines","Squawk"];
    for i in 0..9{let x=20+(i%3) as i32*160;let y=122+(i/3) as i32*58;
        draw(mem,app.font,x,y,150,20,labels[i],MUTED);draw(mem,app.big,x,y+20,155,30,&m.flight[i],TEXT);}
    draw(mem,app.font,20,300,460,25,&format!("Last landing rate: {}",m.flight[9]),MUTED);
    drop(m);
    BitBlt(dc,0,0,r.right,r.bottom,mem,0,0,SRCCOPY);SelectObject(mem,old);DeleteObject(bitmap);DeleteDC(mem);EndPaint(app.hwnd,&ps);
}
unsafe fn tray_icon(good:bool)->HICON {
    // Use the embedded PSX icon, drawing a status badge into a 32-bit DIB.
    let base=LoadIconW(GetModuleHandleW(null()),1 as *const u16);
    if base==0{return 0}
    let mut bi:BITMAPINFO=zeroed();bi.bmiHeader.biSize=size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth=32;bi.bmiHeader.biHeight=-32;bi.bmiHeader.biPlanes=1;bi.bmiHeader.biBitCount=32;bi.bmiHeader.biCompression=BI_RGB;
    let dc=CreateCompatibleDC(0);let mut pixels=null_mut();
    let bitmap=CreateDIBSection(dc,&bi,DIB_RGB_COLORS,&mut pixels,0,0);
    if bitmap==0||pixels.is_null(){if bitmap!=0{DeleteObject(bitmap);}DeleteDC(dc);return 0}
    let old=SelectObject(dc,bitmap);std::ptr::write_bytes(pixels as *mut u8,0,4096);DrawIconEx(dc,0,0,base,32,32,0,0,DI_NORMAL);
    let data=std::slice::from_raw_parts_mut(pixels as *mut u32,1024);
    for y in 0..32i32{for x in 0..32i32{let d=(x-25)*(x-25)+(y-25)*(y-25);let i=(y*32+x) as usize;
        if d<=36{data[i]=if d>25{0xff202020}else if good{0xff54c878}else{0xffe7a84b};}
    }}
    SelectObject(dc,old);DeleteDC(dc);
    let mask=CreateBitmap(32,32,1,1,null());let mut info:ICONINFO=zeroed();info.fIcon=1;info.hbmColor=bitmap;info.hbmMask=mask;
    let icon=CreateIconIndirect(&info);DeleteObject(bitmap);DeleteObject(mask);icon
}
unsafe fn tray(app:&mut App,op:u32)->bool{
    let mut d:NOTIFYICONDATAW=zeroed();d.cbSize=size_of::<NOTIFYICONDATAW>() as u32;d.hWnd=app.hwnd;d.uID=1;
    if op!=NIM_DELETE{
        d.uFlags=NIF_ICON|NIF_MESSAGE|NIF_TIP;d.uCallbackMessage=WM_TRAY;
        let m=app.shared.lock().unwrap();let good=m.psx && m.volanta;drop(m);let icon=tray_icon(good);
        d.hIcon=if icon!=0{icon}else{LoadIconW(GetModuleHandleW(null()),1 as *const u16)};
        let t=w(if good{"PSX Volanta Bridge - Connected"}else{"PSX Volanta Bridge - Waiting for connection"});d.szTip[..t.len()].copy_from_slice(&t);
        let ok=Shell_NotifyIconW(op,&d)!=0;if icon!=0{DestroyIcon(icon);}
        if ok{app.badge=Some(good);}ok
    }else{Shell_NotifyIconW(op,&d)!=0}
}
// Restore only to a currently available monitor, using its work area.
unsafe fn restored_position(c:&Config,width:i32,height:i32)->(i32,i32){
    let (Some(x),Some(y))=(c.x,c.y) else{return (CW_USEDEFAULT,CW_USEDEFAULT)};
    let r=RECT{left:x,top:y,right:x.saturating_add(width),bottom:y.saturating_add(height)};
    let monitor=MonitorFromRect(&r,MONITOR_DEFAULTTONEAREST);
    let mut info:MONITORINFO=zeroed();info.cbSize=size_of::<MONITORINFO>() as u32;
    if monitor==0||GetMonitorInfoW(monitor,&mut info)==0{return (CW_USEDEFAULT,CW_USEDEFAULT)}
    let work=info.rcWork;
    (x.clamp(work.left,work.right.saturating_sub(width).max(work.left)),
     y.clamp(work.top,work.bottom.saturating_sub(height).max(work.top)))
}
// Called only after a real move, not on every timer tick or during hidden startup.
unsafe fn persist_position(app:&mut App){
    if !app.position_dirty||IsIconic(app.hwnd)!=0||IsWindowVisible(app.hwnd)==0{return}
    let mut r:RECT=zeroed();
    if GetWindowRect(app.hwnd,&mut r)==0{return}
    let mut c=app.shared.lock().unwrap().config.clone();
    if c.x==Some(r.left)&&c.y==Some(r.top){app.position_dirty=false;return}
    c.x=Some(r.left);c.y=Some(r.top);
    // Preserve stored preferences rather than persisting session-only CLI overrides.
    let mut disk=load();disk.x=c.x;disk.y=c.y;
    if save(&disk).is_ok(){
        let mut m=app.shared.lock().unwrap();m.config.x=c.x;m.config.y=c.y;
        app.position_dirty=false;
    }
}
unsafe fn show(app:&mut App){app.hidden=false;if !app.tray{app.tray=tray(app,NIM_ADD);}ShowWindow(app.hwnd,SW_RESTORE);SetForegroundWindow(app.hwnd);}
unsafe fn about(app:&App){msg(app.hwnd,&format!("PSX Volanta Bridge\nVersion {VERSION}\n\nDeveloped by Jamie Janssen\nWritten in Rust\n\nhttps://github.com/JamieJanssen/psx-volanta-bridge\n© 2026 Jamie Janssen"));}
unsafe fn popup(app:&mut App){
    let menu=CreatePopupMenu();
    for (id,label) in [(SHOW,"Show / Hide"),(SETTINGS,"Settings"),(DEBUG,"Debug"),(ABOUT,"About"),(EXIT,"Exit")]{
        if id==EXIT{AppendMenuW(menu,MF_SEPARATOR,0,null());}AppendMenuW(menu,MF_STRING,id as usize,w(label).as_ptr());
    }
    let mut p:POINT=zeroed();GetCursorPos(&mut p);SetForegroundWindow(app.hwnd);
    let cmd=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_RIGHTBUTTON,p.x,p.y,0,app.hwnd,null()) as u16;
    DestroyMenu(menu);PostMessageW(app.hwnd,WM_NULL,0,0);
    if cmd!=0{PostMessageW(app.hwnd,WM_COMMAND,cmd as usize,0);}
}
unsafe fn get_text(h:HWND)->String{let n=GetWindowTextLengthW(h);let mut b=vec![0u16;n as usize+1];let len=GetWindowTextW(h,b.as_mut_ptr(),n+1);String::from_utf16_lossy(&b[..len.max(0) as usize])}
unsafe fn settings(app:&mut App){
    if app.settings!=0{ShowWindow(app.settings,SW_RESTORE);SetForegroundWindow(app.settings);return}
    let h=CreateWindowExW(WS_EX_TOOLWINDOW,w("JamieJets.PSXVolantaBridge.Dialog").as_ptr(),w("Settings").as_ptr(),WS_CAPTION|WS_SYSMENU, CW_USEDEFAULT,CW_USEDEFAULT,390,390,app.hwnd,0,GetModuleHandleW(null()),null());
    if h==0{return}app.settings=h;
    let c=app.shared.lock().unwrap().config.clone();
    for (i,(label,value)) in [("PSX Host",c.host),("PSX Port",c.port.to_string()),("Volanta Host",c.volanta_host)].into_iter().enumerate(){
        let y=18+i as i32*37;child(h,"STATIC",label,0,15,y,140,24,0,app.font);
        app.edit[i]=child(h,"EDIT",&value,0,165,y,190,25,WS_BORDER|WS_TABSTOP|ES_AUTOHSCROLL as u32,app.font);
    }
    app.edit[5]=child(h,"BUTTON","Start Volanta automatically",0,15,135,280,25,WS_TABSTOP|BS_AUTOCHECKBOX as u32,app.font);
    SendMessageW(app.edit[5],0x00f1,c.auto_start_volanta as usize,0);
    app.edit[3]=child(h,"BUTTON","Start minimized",0,15,169,220,25,WS_TABSTOP|BS_AUTOCHECKBOX as u32,app.font);
    SendMessageW(app.edit[3],0x00f1,c.minimized as usize,0);
    child(h,"STATIC","Use --headless to start without a window or\r\nnotification area icon.",0,15,198,345,44,0,app.font);
    app.edit[4]=child(h,"BUTTON","Check for updates",0,15,247,270,25,WS_TABSTOP|BS_AUTOCHECKBOX as u32,app.font);
    SendMessageW(app.edit[4],0x00f1,c.updates as usize,0);
    child(h,"BUTTON","Default",DEFAULTS,15,300,90,28,WS_TABSTOP,app.font);
    child(h,"BUTTON","Save",SAVE,175,300,80,28,WS_TABSTOP,app.font);
    child(h,"BUTTON","Cancel",CANCEL,265,300,90,28,WS_TABSTOP,app.font);
    ShowWindow(h,SW_SHOW);SetForegroundWindow(h);
}
unsafe fn show_update(app:&mut App,u:psx_updater::Update){
    let h=CreateWindowExW(WS_EX_TOOLWINDOW,w("JamieJets.PSXVolantaBridge.Dialog").as_ptr(),w("Update available").as_ptr(),WS_CAPTION|WS_SYSMENU,CW_USEDEFAULT,CW_USEDEFAULT,400,225,if app.headless{0}else{app.hwnd},0,GetModuleHandleW(null()),null());
    if h==0{return}
    if app.headless {SetWindowLongPtrW(h,GWLP_USERDATA,(app as *mut App) as isize);}
    app.update_dialog=h;
    child(h,"STATIC","A new version of PSX Volanta Bridge is available.",0,15,15,360,24,0,app.font);
    child(h,"STATIC",&format!("Installed: {VERSION}"),0,15,48,360,24,0,app.font);
    child(h,"STATIC",&format!("Available: {}",u.version),0,15,75,360,24,0,app.font);
    child(h,"BUTTON","Skip version",UPDATE_SKIP,15,125,110,30,WS_TABSTOP,app.font);
    child(h,"BUTTON","Later",UPDATE_LATER,145,125,100,30,WS_TABSTOP,app.font);
    child(h,"BUTTON","Download",UPDATE_DOWNLOAD,265,125,105,30,WS_TABSTOP,app.font);
    app.update=Some(u);ShowWindow(h,SW_SHOW);SetForegroundWindow(h);
}
unsafe fn debug(app:&mut App){
    if app.debug!=0{ShowWindow(app.debug,SW_RESTORE);SetForegroundWindow(app.debug);return}
    let h=CreateWindowExW(WS_EX_TOOLWINDOW,w("JamieJets.PSXVolantaBridge.Dialog").as_ptr(),w("Debug").as_ptr(),WS_OVERLAPPEDWINDOW,CW_USEDEFAULT,CW_USEDEFAULT,750,450,app.hwnd,0,GetModuleHandleW(null()),null());
    if h==0{return}app.debug=h;app.shared.lock().unwrap().debug=true;
    let mut r:RECT=zeroed();GetClientRect(h,&mut r);
    app.debug_edit=child(h,"EDIT","",0,0,0,r.right,r.bottom,WS_BORDER|WS_VSCROLL|ES_MULTILINE as u32|ES_READONLY as u32|ES_AUTOVSCROLL as u32,app.font);
    SendMessageW(app.debug_edit,0x00c5,2_000_000,0); // EM_SETLIMITTEXT
    app.debug_text.clear();ShowWindow(h,SW_SHOW);SetForegroundWindow(h);
}
unsafe extern "system" fn dialog_proc(h:HWND,msgid:u32,wp:WPARAM,lp:LPARAM)->LRESULT{
    let owner=GetWindow(h,GW_OWNER);
    // Headless update dialogs have no owner; store App directly on the dialog.
    let p=if owner!=0 {GetWindowLongPtrW(owner,GWLP_USERDATA) as *mut App}
        else {GetWindowLongPtrW(h,GWLP_USERDATA) as *mut App};
    if p.is_null(){return DefWindowProcW(h,msgid,wp,lp)}
    let app=&mut *p;
    match msgid{
        WM_COMMAND if h==app.settings=>{
            match wp as u16{
                SAVE=>{
                    let host=get_text(app.edit[0]).trim().to_string();let port=get_text(app.edit[1]).parse::<u16>();let volanta_host=get_text(app.edit[2]).trim().to_string();
                    if let Ok(port)=port{if !host.is_empty()&&!host.contains(['\r','\n'])&&!volanta_host.is_empty()&&!volanta_host.contains(['\r','\n'])&&port!=0{
                        let (skipped,x,y)={let m=app.shared.lock().unwrap();(m.config.skipped.clone(),m.config.x,m.config.y)};
                        let c=Config{host,port,volanta_host,auto_start_volanta:SendMessageW(app.edit[5],0x00f0,0,0)==1,minimized:SendMessageW(app.edit[3],0x00f0,0,0)==1,updates:SendMessageW(app.edit[4],0x00f0,0,0)==1,skipped,x,y};
                        match save(&c){Ok(())=>{let enabled=c.updates;app.shared.lock().unwrap().config=c;app.updater.set_enabled(enabled,update_config());if !enabled && app.update_dialog!=0{PostMessageW(app.update_dialog,WM_CLOSE,0,0);}PostMessageW(h,WM_CLOSE,0,0);},Err(e)=>msg(h,&format!("Cannot save INI: {e}"))}return 0;
                    }}msg(h,"Enter valid PSX and Volanta hosts and PSX port.");
                },
                DEFAULTS=>{
                    let c=Config::default();
                    SetWindowTextW(app.edit[0],w(&c.host).as_ptr());
                    SetWindowTextW(app.edit[1],w(&c.port.to_string()).as_ptr());
                    SetWindowTextW(app.edit[2],w(&c.volanta_host).as_ptr());
                    SendMessageW(app.edit[3],0x00f1,c.minimized as usize,0);
                    SendMessageW(app.edit[4],0x00f1,c.updates as usize,0);
                    SendMessageW(app.edit[5],0x00f1,c.auto_start_volanta as usize,0);
                },
                CANCEL=>{PostMessageW(h,WM_CLOSE,0,0);},_=>{}
            }0
        },
        WM_COMMAND if h==app.update_dialog=>{
            match wp as u16{
                UPDATE_DOWNLOAD=>{if app.shared.lock().unwrap().config.updates{if let Some(u)=&app.update{ShellExecuteW(h,w("open").as_ptr(),w(&u.url).as_ptr(),null(),null(),SW_SHOWNORMAL);}}},
                UPDATE_SKIP=>{if let Some(u)=&app.update{let mut c=app.shared.lock().unwrap().config.clone();c.skipped=u.version.to_string();if save(&c).is_ok(){app.shared.lock().unwrap().config.skipped=c.skipped;}}},
                UPDATE_LATER=>{},_=>return 0
            }PostMessageW(h,WM_CLOSE,0,0);0
        },
        WM_CLOSE=>{if h==app.update_dialog{app.update_dialog=0;app.update=None;}if h==app.settings{app.settings=0;}if h==app.debug{app.debug=0;app.debug_edit=0;app.shared.lock().unwrap().debug=false;}DestroyWindow(h);0},
        WM_SIZE if h==app.debug&&app.debug_edit!=0=>{let mut r:RECT=zeroed();GetClientRect(h,&mut r);MoveWindow(app.debug_edit,0,0,r.right,r.bottom,1);0},
        _=>DefWindowProcW(h,msgid,wp,lp)
    }
}
unsafe extern "system" fn proc(h:HWND,id:u32,wp:WPARAM,lp:LPARAM)->LRESULT{
    if id==WM_NCCREATE{let c=&*(lp as *const CREATESTRUCTW);SetWindowLongPtrW(h,GWLP_USERDATA,c.lpCreateParams as isize);(*(c.lpCreateParams as *mut App)).hwnd=h;return 1}
    let p=GetWindowLongPtrW(h,GWLP_USERDATA) as *mut App;if p.is_null(){return DefWindowProcW(h,id,wp,lp)}
    let a=&mut *p;
    if id==a.taskbar&&id!=0{a.tray=false;if !a.hidden{a.tray=tray(a,NIM_ADD);if !a.tray{ShowWindow(h,SW_SHOW);}}return 0}
    match id{
        WM_PAINT=>{paint(a);0},WM_ERASEBKGND=>1,
        WM_EXITSIZEMOVE=>{a.position_dirty=true;persist_position(a);0},
        WM_SYSCOMMAND if wp & 0xfff0 == SC_MINIMIZE as usize=>{
            // Never put a working tray application in the taskbar's minimized state.
            if !a.hidden && !a.tray{a.tray=tray(a,NIM_ADD);}
            if a.tray||a.hidden{ShowWindow(h,SW_HIDE);0}else{DefWindowProcW(h,id,wp,lp)}
        },
        WM_CLOSE=>{if !a.hidden && !a.tray{a.tray=tray(a,NIM_ADD);}if a.tray||a.hidden{ShowWindow(h,SW_HIDE);}else{ShowWindow(h,SW_MINIMIZE);}0},
        WM_SHOW=>{show(a);0},
        WM_TRAY=>{match lp as u32{WM_LBUTTONUP=>show(a),WM_RBUTTONUP=>popup(a),_=>{}}0},
        WM_COMMAND=>{match wp as u16{
            SHOW=>{if IsWindowVisible(h)!=0{ShowWindow(h,SW_HIDE);}else{show(a);}},
            SETTINGS=>settings(a),DEBUG=>debug(a),ABOUT=>about(a),EXIT=>{PostMessageW(h,WM_APP+3,0,0);},_=>{}
        }0},
        x if x==WM_APP+3=>{DestroyWindow(h);0},
        WM_TIMER=>{
            if let Some(result)=a.updater.poll(update_config()) {match result {
                Ok(Some(u))=>{let eligible={let c=&a.shared.lock().unwrap().config;c.updates&&c.skipped!=u.version.to_string()};if eligible&&a.update_dialog==0{show_update(a,u);}},
                Err(e)=>{if a.shared.lock().unwrap().debug{log(&a.shared,format!("[Updater] {e}"));}},_=>{}
            }}
            let m=a.shared.lock().unwrap();let good=m.psx&&m.volanta;drop(m);
            if !a.hidden{if !a.tray{a.tray=tray(a,NIM_ADD);}else if a.badge!=Some(good){tray(a,NIM_MODIFY);}}
            if IsWindowVisible(h)!=0 && IsIconic(h)==0{
                let next=a.snapshot();
                if a.display_cache.as_ref()!=Some(&next){
                    a.display_cache=Some(next);InvalidateRect(h,null(),0);
                }
            }else{a.display_cache=None;}
            if a.debug_edit!=0 && IsWindowVisible(a.debug)!=0 && IsIconic(a.debug)==0{
                // Append only the new lines. Rebuilding the Edit control every tick
                // resets the scroll position and prevents reliable Ctrl+C.
                let snapshot=a.shared.lock().unwrap().logs.iter().cloned().collect::<Vec<_>>().join("\r\n");
                if snapshot!=a.debug_text{
                    let old_lines:Vec<&str>=if a.debug_text.is_empty(){vec![]}else{a.debug_text.split("\r\n").collect()};
                    let new_lines:Vec<&str>=if snapshot.is_empty(){vec![]}else{snapshot.split("\r\n").collect()};
                    let max_overlap=old_lines.len().min(new_lines.len());
                    let overlap=(0..=max_overlap).rev().find(|&n|
                        old_lines[old_lines.len()-n..]==new_lines[..n]).unwrap_or(0);
                    let fresh=&new_lines[overlap..];
                    if !fresh.is_empty(){
                        let edit=a.debug_edit;
                        let mut scroll:SCROLLINFO=zeroed();
                        scroll.cbSize=size_of::<SCROLLINFO>() as u32;
                        scroll.fMask=SIF_ALL;
                        let has_scroll=GetScrollInfo(edit,SB_VERT,&mut scroll)!=0;
                        let at_bottom=!has_scroll ||
                            i64::from(scroll.nPos)+i64::from(scroll.nPage)>=i64::from(scroll.nMax);
                        let first=SendMessageW(edit,0x00ce,0,0) as isize; // EM_GETFIRSTVISIBLELINE
                        let mut sel_start:u32=0;
                        let mut sel_end:u32=0;
                        SendMessageW(edit,0x00b0,(&mut sel_start as *mut u32) as usize,
                            (&mut sel_end as *mut u32) as isize); // EM_GETSEL
                        // A selection implies that the user is reading, not following.
                        let follow=at_bottom && sel_start==sel_end;
                        let prefix=if GetWindowTextLengthW(edit)>0{"\r\n"}else{""};
                        let added=format!("{}{}",prefix,fresh.join("\r\n"));
                        SendMessageW(edit,WM_SETREDRAW,0,0);
                        SendMessageW(edit,0x00b1,usize::MAX,-1); // EM_SETSEL at end
                        let wide=w(&added);
                        SendMessageW(edit,0x00c2,0,wide.as_ptr() as isize); // EM_REPLACESEL
                        // Restore the selection so users can copy log lines normally.
                        if follow{
                            SendMessageW(edit,0x00b1,usize::MAX,-1);
                            SendMessageW(edit,0x00b7,0,0); // EM_SCROLLCARET
                        }else{
                            SendMessageW(edit,0x00b1,sel_start as usize,sel_end as isize);
                            let after=SendMessageW(edit,0x00ce,0,0) as isize;
                            SendMessageW(edit,0x00b6,0,first-after); // EM_LINESCROLL
                        }
                        SendMessageW(edit,WM_SETREDRAW,1,0);
                        InvalidateRect(edit,null(),1);
                        // Avoid an ever-growing Windows EDIT text buffer. This safety
                        // reset is rare; regular 400-line ring-buffer rollover does not
                        // rebuild the control.
                        if GetWindowTextLengthW(edit)>1_500_000{
                            SetWindowTextW(edit,w(&snapshot).as_ptr());
                            if follow{
                                SendMessageW(edit,0x00b1,usize::MAX,-1);
                                SendMessageW(edit,0x00b7,0,0);
                            }
                        }
                    }
                    a.debug_text=snapshot;
                }
            }0
        },
        WM_DESTROY=>{persist_position(a);if a.tray{tray(a,NIM_DELETE);}PostQuitMessage(0);0},
        _=>DefWindowProcW(h,id,wp,lp)
    }
}
pub(super) fn main()->Result<(),Box<dyn std::error::Error>>{
    let mut c=load();let mut hide=false;let mut debug_start=false;
    let mut args=std::env::args().skip(1);
    while let Some(arg)=args.next(){match arg.as_str(){
        "--headless"=>hide=true,"--debug"=>debug_start=true,
        "--help"|"-h"=>{fatal("Options: --headless, --debug, -ip HOST, -port PORT, --volanta-host HOST");return Ok(())},
        "-ip"|"--ip"=>c.host=args.next().ok_or("Missing host")?,
        "-port"|"--port"=>c.port=args.next().ok_or("Missing port")?.parse()?,
        "--volanta-host"=>c.volanta_host=args.next().ok_or("Missing Volanta host")?,
        _=>return Err(format!("Unknown argument: {arg}").into())
    }}
    if c.host.trim().is_empty()||c.volanta_host.trim().is_empty()||c.port==0{return Err("Invalid configuration".into())}
    unsafe{
        let mutex=CreateMutexW(null(),0,w("Local\\JamieJets.PSXVolantaBridge").as_ptr());let already=GetLastError()==ERROR_ALREADY_EXISTS;
        if mutex==0{return Err(std::io::Error::last_os_error().into())}
        if already{
            if !hide{for _ in 0..40{let h=FindWindowW(w(CLASS).as_ptr(),null());if h!=0{PostMessageW(h,WM_SHOW,0,0);break}thread::sleep(Duration::from_millis(50));}}
            CloseHandle(mutex);return Ok(())
        }
        let shared=Arc::new(Mutex::new(Model::new(c.clone(),debug_start&&!hide)));
        
        let instance=GetModuleHandleW(null());let icon=LoadIconW(instance,1 as *const u16);
        let mut wc:WNDCLASSW=zeroed();wc.lpfnWndProc=Some(proc);wc.hInstance=instance;wc.hIcon=icon;wc.hCursor=LoadCursorW(0,IDC_ARROW);let class=w(CLASS);wc.lpszClassName=class.as_ptr();
        if RegisterClassW(&wc)==0{return Err(std::io::Error::last_os_error().into())}
        let mut dialog:WNDCLASSW=zeroed();dialog.lpfnWndProc=Some(dialog_proc);dialog.hInstance=instance;dialog.hCursor=wc.hCursor;dialog.hbrBackground=(COLOR_WINDOW+1) as HBRUSH;let dc=w("JamieJets.PSXVolantaBridge.Dialog");dialog.lpszClassName=dc.as_ptr();RegisterClassW(&dialog);
        let mut app=Box::new(App{shared:shared.clone(),hwnd:0,tray:false,hidden:hide,badge:None,taskbar:RegisterWindowMessageW(w("TaskbarCreated").as_ptr()),font:font(15,false),big:font(23,true),settings:0,debug:0,edit:[0;6],updater:psx_updater::Checker::default(),headless:hide,update_dialog:0,update:None,debug_edit:0,debug_text:String::new(),display_cache:None,position_dirty:false});
        let style=WS_CAPTION|WS_SYSMENU|WS_MINIMIZEBOX;let mut rect=RECT{left:0,top:0,right:510,bottom:380};AdjustWindowRectEx(&mut rect,style,0,0);
        let (x,y)=restored_position(&c,rect.right-rect.left,rect.bottom-rect.top);
        let h=CreateWindowExW(0,class.as_ptr(),w(&format!("PSX Volanta Bridge {VERSION}")).as_ptr(),style,x,y,rect.right-rect.left,rect.bottom-rect.top,0,0,instance,(&mut *app as *mut App).cast());
        if h==0{return Err(std::io::Error::last_os_error().into())}
        child(h,"BUTTON","Settings",SETTINGS,20,340,100,28,WS_TABSTOP,app.font);
        child(h,"BUTTON","Debug",DEBUG,130,340,100,28,WS_TABSTOP,app.font);
        child(h,"BUTTON","About",ABOUT,240,340,100,28,WS_TABSTOP,app.font);
        child(h,"BUTTON","Exit",EXIT,400,340,90,28,WS_TABSTOP,app.font);
        if !hide{app.tray=tray(&mut app,NIM_ADD);if !c.minimized||!app.tray{ShowWindow(h,SW_SHOW);}if debug_start{debug(&mut app);}}
        SetTimer(h,1,500,None);thread::spawn(move||super::worker(shared));
        app.updater.set_enabled(c.updates,update_config());
        let mut message:MSG=zeroed();while GetMessageW(&mut message,0,0,0)>0{TranslateMessage(&message);DispatchMessageW(&message);}
        DeleteObject(app.font);DeleteObject(app.big);CloseHandle(mutex);
    }Ok(())
}
