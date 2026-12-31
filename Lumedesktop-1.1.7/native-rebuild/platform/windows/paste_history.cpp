#include "platform/windows/paste_history.h"
#include "platform/windows/paste_popup.h"
#include "core/paste_selection.h"
#include <windows.h>
#include <wtsapi32.h>
#include <objbase.h>
#include <uiautomation.h>
#include <wrl/client.h>
#include <atomic>
#include <future>
#include <mutex>
#include <thread>
#include <cwchar>
#include <iterator>

namespace lume::platform::windows {
namespace {
using paste::Effect;
constexpr UINT Step=WM_APP+512,StopMessage=WM_APP+513,HistoryReduced=WM_APP+514;
constexpr UINT_PTR Hold=33,Retry=34,Commit=35;
constexpr auto Class=L"Lens.LocalTextPicker.1";
bool Down(int key){return (GetAsyncKeyState(key)&0x8000)!=0;}
bool OtherModifier(){return Down(VK_MENU)||Down(VK_SHIFT)||Down(VK_LWIN)||Down(VK_RWIN);}
bool OnInputDesktop(){
    const auto h=OpenInputDesktop(0,FALSE,DESKTOP_READOBJECTS);
    if(!h)return false;
    wchar_t name[40]{};DWORD length=0;
    const bool ok=GetUserObjectInformationW(h,UOI_NAME,name,sizeof(name),&length)&&!_wcsicmp(name,L"Default");
    CloseDesktop(h);return ok;
}
// Let Windows route the real key combination if delivery via SendInput
// would cross a process-integrity boundary. No attempt to elevate.
bool CanDeliver(HWND field){
    DWORD pid=0;
    if(!GetWindowThreadProcessId(field,&pid)||!pid)return false;
    if(pid==GetCurrentProcessId())return true;
    // Compare integrity levels rather than treating every elevated target
    // as inaccessible even when both processes have the same integrity.
    const auto level=[](HANDLE process,DWORD& out){
        HANDLE token=nullptr;
        if(!OpenProcessToken(process,TOKEN_QUERY,&token))return false;
        alignas(TOKEN_MANDATORY_LABEL) BYTE buffer[sizeof(TOKEN_MANDATORY_LABEL)+SECURITY_MAX_SID_SIZE]{};
        DWORD bytes=0;
        const bool read=GetTokenInformation(token,TokenIntegrityLevel,buffer,sizeof(buffer),&bytes)!=FALSE;
        CloseHandle(token);
        if(!read)return false;
        const auto sid=reinterpret_cast<const TOKEN_MANDATORY_LABEL*>(buffer)->Label.Sid;
        if(!sid||!IsValidSid(sid))return false;
        const auto count=*GetSidSubAuthorityCount(sid);
        if(!count)return false;
        out=*GetSidSubAuthority(sid,count-1);return true;
    };
    const auto proc=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,pid);
    if(!proc)return false;
    DWORD target=0,own=0;
    const bool normal=level(proc,target)&&level(GetCurrentProcess(),own)&&target<=own;
    CloseHandle(proc);
    return normal;
}
struct FieldCheck {
    HWND window=nullptr;
    std::atomic<bool> ready{false},cancelled{false};
    bool password=false;
    std::vector<int> id;
};
std::atomic_flag checkingField=ATOMIC_FLAG_INIT;
void InspectFocusedField(FieldCheck& field){
    using Microsoft::WRL::ComPtr;
    ComPtr<IUIAutomation> automation;
    if(field.cancelled||GetForegroundWindow()!=field.window||
       FAILED(CoCreateInstance(__uuidof(CUIAutomation8),nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&automation))))return;
    ComPtr<IUIAutomation2> limits;
    if(SUCCEEDED(automation.As(&limits))&&limits){limits->put_ConnectionTimeout(80);limits->put_TransactionTimeout(80);}
    ComPtr<IUIAutomationElement> control;
    if(field.cancelled||FAILED(automation->GetFocusedElement(&control))||!control)return;
    // Only a sensitivity flag and an opaque UIA identity, never field text.
    BOOL secret=FALSE;
    if(SUCCEEDED(control->get_CurrentIsPassword(&secret))&&secret){field.password=true;return;}
    SAFEARRAY* array=nullptr;
    const auto hr=control->GetRuntimeId(&array);
    std::unique_ptr<SAFEARRAY,decltype(&SafeArrayDestroy)> dispose(array,&SafeArrayDestroy);
    LONG lo=0,hi=-1;
    if(FAILED(hr)||!array||SafeArrayGetDim(array)!=1||SafeArrayGetElemsize(array)!=sizeof(int)||
       FAILED(SafeArrayGetLBound(array,1,&lo))||FAILED(SafeArrayGetUBound(array,1,&hi))||
       hi<lo||static_cast<long long>(hi)-lo>=64)return;
    for(LONG pos=lo;;++pos){
        int value=0;
        if(FAILED(SafeArrayGetElement(array,&pos,&value))){field.id.clear();return;}
        field.id.push_back(value);
        if(pos==hi)break;
    }
}
void CALLBACK CheckFieldWorker(PTP_CALLBACK_INSTANCE,void* param)noexcept{
    std::unique_ptr<std::shared_ptr<FieldCheck>> ticket(static_cast<std::shared_ptr<FieldCheck>*>(param));
    auto& request=**ticket;
    if(SUCCEEDED(CoInitializeEx(nullptr,COINIT_MULTITHREADED))){
        try{InspectFocusedField(request);}catch(...){request.id.clear();}
        CoUninitialize();
    }
    checkingField.clear();request.ready=true;
}
std::shared_ptr<FieldCheck> BeginCheck(HWND window){
    auto state=std::make_shared<FieldCheck>();state->window=window;
    auto ticket=std::make_unique<std::shared_ptr<FieldCheck>>(state);
    if(checkingField.test_and_set())return {};
    if(!TrySubmitThreadpoolCallback(CheckFieldWorker,ticket.get(),nullptr)){checkingField.clear();return {};}
    ticket.release();return state;
}
struct Destination {
    HWND window=nullptr,focus=nullptr;
    DWORD thread=0;
    bool Read(){
        window=GetForegroundWindow();
        if(!window||!IsWindowVisible(window))return false;
        thread=GetWindowThreadProcessId(window,nullptr);
        GUITHREADINFO info{sizeof(info)};
        if(!thread||!GetGUIThreadInfo(thread,&info))return false;
        // Chromium / Qt may own keyboard focus on the host and have no child HWND.
        focus=info.hwndFocus?info.hwndFocus:window;
        if(!IsWindowEnabled(focus))return false;
        wchar_t name[100]{};
        GetClassNameW(focus,name,static_cast<int>(std::size(name)));
        if((!_wcsicmp(name,L"Edit")||!_wcsnicmp(name,L"RichEdit",8))&&
           (GetWindowLongPtrW(focus,GWL_STYLE)&ES_PASSWORD))return false;
        return true;
    }
    bool Current()const{
        Destination now;
        return now.Read()&&now.thread==thread&&now.window==window&&now.focus==focus;
    }
};
// The flags are application-provided. Absence of a readable allow value
// when a privacy flag is present is treated as an exclusion.
bool ForbidHistory(){
    static const UINT excluded=RegisterClipboardFormatW(L"ExcludeClipboardContentFromMonitorProcessing");
    static const UINT history=RegisterClipboardFormatW(L"CanIncludeInClipboardHistory");
    static const UINT sensitive=RegisterClipboardFormatW(L"Clipboard Viewer Ignore");
    static const UINT secret=RegisterClipboardFormatW(L"application/x-kde-passwordManagerHint");
    if(!excluded||!history||IsClipboardFormatAvailable(excluded)||IsClipboardFormatAvailable(sensitive)||
       IsClipboardFormatAvailable(CF_BITMAP)||IsClipboardFormatAvailable(CF_DIB)||IsClipboardFormatAvailable(CF_DIBV5)||
       IsClipboardFormatAvailable(secret)||IsClipboardFormatAvailable(CF_HDROP))return true;
    if(!IsClipboardFormatAvailable(history))return false;
    const HANDLE h=GetClipboardData(history);
    if(!h||GlobalSize(h)<sizeof(DWORD))return true;
    const auto p=static_cast<const DWORD*>(GlobalLock(h));
    if(!p)return true;
    const bool skip=*p!=1;GlobalUnlock(h);return skip;
}
INPUT Key(WORD key,bool up){
    INPUT input{};input.type=INPUT_KEYBOARD;input.ki.wVk=key;
    input.ki.dwFlags=up?KEYEVENTF_KEYUP:0;return input;
}
void NativePaste(){
    INPUT keys[]={Key(VK_CONTROL,false),Key('V',false),Key('V',true),Key(VK_CONTROL,true)};
    if(Down(VK_CONTROL))SendInput(2,keys+1,sizeof(INPUT));
    else SendInput(4,keys,sizeof(INPUT));
}
void Insert(const Destination& where,const std::wstring& text){
    // Do not replace the real clipboard: a temporary overwrite could otherwise
    // be propagated to another phone, history manager or cloud clipboard.
    for(std::size_t at=0;at<text.size();){
        if(!where.Current()||OtherModifier()||Down(VK_CONTROL))return;
        INPUT keys[256]{};UINT n=0;
        do{
            wchar_t ch=text[at++];
            if(ch==L'\r'&&at<text.size()&&text[at]==L'\n')++at;
            if(ch==L'\n')ch=L'\r';
            INPUT part{};part.type=INPUT_KEYBOARD;part.ki.wScan=ch;part.ki.dwFlags=KEYEVENTF_UNICODE;
            keys[n++]=part;part.ki.dwFlags|=KEYEVENTF_KEYUP;keys[n++]=part;
        }while(at<text.size()&&(n<254||(n==254&&text[at]>=0xdc00&&text[at]<=0xdfff)));
        const auto sent=SendInput(n,keys,sizeof(INPUT));SecureZeroMemory(keys,sizeof(keys));
        if(sent!=n)return;
    }
}
}
struct PasteHistory::Worker {
    inline static thread_local Worker* listener=nullptr;
    HWND hwnd=nullptr;
    HHOOK hook=nullptr,wheelHook=nullptr;
    std::atomic<bool> stopping{false};
    std::thread thread;
    std::unique_ptr<PastePopup> popup;
    std::mutex settings;
    PasteAppearance look{};
    int retention=paste::DefaultLimit;
    std::function<void()> changed;
    // Settings and the picker share the bounded list. UI commands trim it
    // synchronously, but HWND/render state stays on this worker's thread.
    std::vector<std::wstring> entries;
    std::atomic<std::uint64_t> revision{0};
    std::uint64_t chordRevision=0;
    DWORD clearedSequence=0;
    bool skipCleared=false;
    paste::Selection selection;
    Destination destination;
    bool locked=false,consume=false,consumeEsc=false,inView=false,currentText=false;
    DWORD sequence=0,chordSequence=0;
    bool waitingForField=false;
    unsigned retries=0;
    std::uint64_t serial=0,recheckAt=0;
    std::shared_ptr<FieldCheck> initial,recheck;
    Effect pending=Effect::None;
    bool insertQueued=false;
    int Count(){
        std::lock_guard lock(settings);
        return static_cast<int>(entries.size());
    }
    void Notify()noexcept{
        try{
            std::function<void()> wake;
            {std::lock_guard lock(settings);wake=changed;}
            if(wake&&!stopping)wake();
        }catch(...){}
    }
    void SetLimit(int value){
        {
            std::lock_guard lock(settings);
            retention=paste::ClampLimit(value);
            if(entries.size()<=static_cast<std::size_t>(retention))return;
            ++revision;
            paste::Trim(entries,static_cast<std::size_t>(retention));
        }
        PostMessageW(hwnd,HistoryReduced,0,0);
        Notify();
    }
    void Clear(){
        bool hadEntries;
        {
            std::lock_guard lock(settings);
            ++revision;
            hadEntries=!entries.empty();
            // A queued clipboard notification or busy retry for the old
            // sequence may not repopulate the list after the user clears it.
            clearedSequence=GetClipboardSequenceNumber();skipCleared=true;
            paste::Trim(entries,0);
        }
        PostMessageW(hwnd,HistoryReduced,0,0);
        if(hadEntries)Notify();
    }
    void AttachWheel(){
        if(!wheelHook)wheelHook=SetWindowsHookExW(WH_MOUSE_LL,Mouse,GetModuleHandleW(nullptr),0);
    }
    void DetachWheel(){
        if(wheelHook)UnhookWindowsHookEx(std::exchange(wheelHook,nullptr));
    }
    void PollSelection(){
        const auto now=GetTickCount64();
        if(chordRevision!=revision||!destination.Current()||OtherModifier()||Down(VK_LBUTTON)||Down(VK_RBUTTON)||
           chordSequence!=GetClipboardSequenceNumber()){Reset();return;}
        const auto elapsed=now-selection.since;
        if(elapsed>=150&&!initial)initial=BeginCheck(destination.window);
        if(initial&&initial->ready&&initial->password){Reset();return;}
        if(elapsed>=paste::HoldMs&&(!initial||!initial->ready)){
            // A slow accessibility provider must not silently swallow Ctrl+V.
            // Show a content-free placeholder until the password check returns.
            if(!waitingForField&&Down(VK_CONTROL)&&OnInputDesktop()){
                if(!popup)popup=std::make_unique<PastePopup>();
                PasteAppearance current;
                {std::lock_guard lock(settings);current=look;}
                waitingForField=popup->Show(destination.window,destination.focus,{},1,current);
                if(waitingForField)AttachWheel();
            }
            if(elapsed>=2500)Reset();
            return;
        }
        if(!selection.showing){
            selection.count=static_cast<std::size_t>(Count());
            selection.index=currentText&&sequence==chordSequence?0:selection.count;
        }
        Dispatch(selection.Tick(now,Down(VK_CONTROL)));
    }
    void Reset(){
        DetachWheel();
        ++serial;selection={};inView=waitingForField=false;pending=Effect::None;insertQueued=false;
        if(initial)initial->cancelled=true;
        if(recheck)recheck->cancelled=true;
        initial.reset();recheck.reset();recheckAt=0;
        if(hwnd){KillTimer(hwnd,Hold);KillTimer(hwnd,Commit);}
        if(popup)popup->Hide();
    }
    void Purge(){
        Reset();currentText=false;retries=0;
        if(hwnd)KillTimer(hwnd,Retry);
        bool hadEntries;
        {
            std::lock_guard lock(settings);
            ++revision;
            hadEntries=!entries.empty();
            paste::Trim(entries,0);
        }
        if(hadEntries)Notify();
    }
    void Remember(){
        KillTimer(hwnd,Retry);
        if(stopping||locked)return;
        if(!OnInputDesktop()){Purge();return;}
        const auto before=revision.load();
        {
            std::lock_guard lock(settings);
            if(skipCleared&&clearedSequence==sequence)return;
        }
        if(!OpenClipboard(hwnd)){
            if(++retries<=10)SetTimer(hwnd,Retry,retries<=4?30u:90u,nullptr);
            return;
        }
        struct Close {~Close(){CloseClipboard();}} close;
        if(!IsClipboardFormatAvailable(CF_UNICODETEXT)||ForbidHistory())return;
        auto handle=GetClipboardData(CF_UNICODETEXT);
        const auto chars=handle?GlobalSize(handle)/sizeof(wchar_t):0;
        auto data=chars?static_cast<const wchar_t*>(GlobalLock(handle)):nullptr;
        if(!data)return;
        struct Release {HANDLE h;~Release(){GlobalUnlock(h);}} lockedText{handle};
        const auto limit=std::min<std::size_t>(chars,paste::TextLimit+1);
        const auto count=wcsnlen_s(data,limit);
        if(!count||count>=limit||count>paste::TextLimit)return;
        const auto rendered=GetClipboardSequenceNumber();
        if(selection.active&&selection.showing)Reset();
        if(selection.active&&chordSequence==sequence)chordSequence=rendered;
        sequence=rendered;
        bool resized;
        {
            std::lock_guard lock(settings);
            if(before!=revision||(skipCleared&&clearedSequence==rendered))return;
            skipCleared=false;
            const auto size=entries.size();
            currentText=paste::Keep(entries,std::wstring(data,count),retention);
            resized=entries.size()!=size;
        }
        if(resized)Notify();
    }
    void Post(Effect effect){
        if(effect==Effect::None)return;
        if(effect==Effect::Cancel)insertQueued=false;
        pending=effect;
        if(!PostMessageW(hwnd,Step,0,static_cast<LPARAM>(serial)))pending=Effect::None;
    }
    void Dispatch(Effect effect){
        if(effect==Effect::None)return;
        if(effect==Effect::Cancel||locked||stopping||chordRevision!=revision||!destination.Current()||OtherModifier()||
           chordSequence!=GetClipboardSequenceNumber()||!OnInputDesktop()){Reset();return;}
        if(effect==Effect::Show){
            if(!selection.active)return;
            if(!popup)popup=std::make_unique<PastePopup>();
            PasteAppearance current;
            std::vector<std::wstring> preview;
            {
                std::lock_guard lock(settings);current=look;
                // Painter elides at 256 code units. Avoid duplicating every
                // full clipboard value for a wheel-driven repaint.
                preview.reserve(entries.size());
                for(const auto& text:entries)preview.push_back(text.substr(0,257));
            }
            const bool shown=chordRevision==revision&&
                popup->Show(destination.window,destination.focus,preview,selection.index,current);
            paste::Trim(preview,0);
            if(!shown||chordRevision!=revision){Reset();return;}
            AttachWheel();
            waitingForField=false;inView=true;return;
        }
        if(effect==Effect::Insert){
            if(!inView||!initial||!initial->ready||initial->password){Reset();return;}
            insertQueued=true;
            if(!recheck){
                recheckAt=GetTickCount64();
                recheck=BeginCheck(destination.window);
                if(!recheck){Reset();return;}
            }
            if(Down(VK_CONTROL)||!recheck->ready){
                if(GetTickCount64()-recheckAt>320||!SetTimer(hwnd,Commit,15,nullptr))Reset();
                return;
            }
            if(recheck->password||initial->id!=recheck->id){Reset();return;}
        }
        const auto index=selection.index;
        const bool picked=inView&&index<static_cast<std::size_t>(Count());
        if(effect==Effect::ShortPaste&&waitingForField){Reset();return;}
        Reset();
        if(chordRevision!=revision||!destination.Current()||OtherModifier())return;
        if(effect==Effect::ShortPaste)NativePaste();
        else if(effect==Effect::Insert&&picked&&!Down(VK_CONTROL)){
            if(index==0&&currentText&&sequence==GetClipboardSequenceNumber())NativePaste();
            else {
                std::wstring value;
                {std::lock_guard lock(settings);
                    if(chordRevision!=revision||index>=entries.size())return;
                    value=entries[index];}
                if(chordRevision==revision)Insert(destination,value);
                paste::Wipe(value);
            }
        }
    }
    bool HandleKey(DWORD key,bool down){
        // Only the selector chord, its modifiers and cancellation have state.
        // Never process arbitrary typed characters or synthesized strokes.
        if(key==VK_ESCAPE){
            if(!down&&consumeEsc){consumeEsc=false;return true;}
            if(down&&(selection.active||consumeEsc||inView)){
                consumeEsc=true;Post(selection.Cancel());return true;
            }
            return false;
        }
        if(key==VK_LCONTROL||key==VK_RCONTROL||key==VK_CONTROL){
            if(!down&&selection.active&&!Down(key==VK_RCONTROL?VK_LCONTROL:VK_RCONTROL))
                Post(selection.ReleaseCtrl());
            return false;
        }
        if(key!='V'){
            if(down&&(selection.active||inView))Post(selection.Cancel());
            return false;
        }
        if(!down){
            if(!consume)return false;
            consume=false;
            if(selection.active)Post(selection.ReleaseV(Down(VK_CONTROL)));
            return true;
        }
        if(consume)return true;
        // A screenshot, a file or a protected clipboard update must not
        // disable the chooser. The user must explicitly select older text.
        if(stopping||locked||!Down(VK_CONTROL)||OtherModifier())return false;
        if(selection.active){
            consume=true;Post(selection.PressV(true));return true;
        }
        if(inView||pending!=Effect::None||!destination.Read()||!CanDeliver(destination.focus))return false;
        if(!SetTimer(hwnd,Hold,25,nullptr))return false;
        chordSequence=GetClipboardSequenceNumber();
        chordRevision=revision.load();
        ++serial;selection.Begin(GetTickCount64(),static_cast<std::size_t>(Count()),currentText&&sequence==chordSequence);consume=true;
        return true;
    }
    static LRESULT CALLBACK Mouse(int code,WPARAM msg,LPARAM arg){
        auto* self=listener;
        // A nonactivating picker is click-through. Only consume vertical
        // wheel motion while it is visible and Ctrl is still held, otherwise
        // the user's editor, browser or desktop receives the event normally.
        if(code==HC_ACTION&&msg==WM_MOUSEWHEEL&&self&&self->wheelHook&&
           (self->inView||self->waitingForField)&&self->selection.active&&
           !self->locked&&!self->stopping&&self->chordRevision==self->revision&&
           Down(VK_CONTROL)&&!OtherModifier()&&GetForegroundWindow()==self->destination.window&&
           self->chordSequence==GetClipboardSequenceNumber()){
            const auto& event=*reinterpret_cast<const MSLLHOOKSTRUCT*>(arg);
            if(!(event.flags&LLMHF_INJECTED)){
                if(self->inView)self->Post(self->selection.Wheel(GET_WHEEL_DELTA_WPARAM(event.mouseData),true));
                return 1;
            }
        }
        return CallNextHookEx(nullptr,code,msg,arg);
    }
    static LRESULT CALLBACK Keyboard(int code,WPARAM msg,LPARAM arg){
        if(code==HC_ACTION&&listener){
            const auto& event=*reinterpret_cast<const KBDLLHOOKSTRUCT*>(arg);
            const bool down=msg==WM_KEYDOWN||msg==WM_SYSKEYDOWN;
            if(!(event.flags&LLKHF_INJECTED)&&(down||msg==WM_KEYUP||msg==WM_SYSKEYUP)&&
               listener->HandleKey(event.vkCode,down))return 1;
        }
        return CallNextHookEx(nullptr,code,msg,arg);
    }
    static LRESULT CALLBACK Wnd(HWND w,UINT msg,WPARAM wp,LPARAM lp){
        auto* self=listener;
        if(!self||w!=self->hwnd)return DefWindowProcW(w,msg,wp,lp);
        try{
            if(msg==StopMessage){PostQuitMessage(0);return 0;}
            if(msg==HistoryReduced){
                if(self->chordRevision!=self->revision)self->Reset();
                if(!self->Count())self->currentText=false;
                return 0;
            }
            if(msg==WM_WTSSESSION_CHANGE){
                if(wp==WTS_SESSION_LOCK||wp==WTS_SESSION_LOGOFF||wp==WTS_CONSOLE_DISCONNECT||wp==WTS_REMOTE_DISCONNECT){
                    self->locked=true;self->consume=self->consumeEsc=false;self->Purge();
                }else if(wp==WTS_SESSION_UNLOCK||wp==WTS_CONSOLE_CONNECT||wp==WTS_REMOTE_CONNECT){
                    self->sequence=GetClipboardSequenceNumber();self->locked=wp!=WTS_SESSION_UNLOCK&&!OnInputDesktop();
                }
                return 0;
            }
            if(msg==WM_CLIPBOARDUPDATE){
                const auto seq=GetClipboardSequenceNumber();
                if(!self->locked&&seq!=self->sequence){
                    self->sequence=seq;self->retries=0;self->currentText=false;
                    if(!self->selection.active||self->selection.showing||seq!=self->chordSequence)self->Reset();
                    self->Remember();
                }
                return 0;
            }
            if(msg==Step){
                if(lp==static_cast<LPARAM>(self->serial))self->Dispatch(std::exchange(self->pending,Effect::None));
                return 0;
            }
            if(msg==WM_TIMER){
                if(wp==Retry)self->Remember();
                if(wp==Commit&&self->insertQueued&&self->inView&&!self->selection.active){
                    KillTimer(w,Commit);
                    self->Dispatch(Effect::Insert);
                }
                if(wp==Hold&&self->selection.active)self->PollSelection();
                return 0;
            }
        }catch(...){self->Purge();}
        return DefWindowProcW(w,msg,wp,lp);
    }
    void Run(std::promise<bool> ready){
        const bool com=SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED));
        listener=this;
        auto module=GetModuleHandleW(nullptr);
        WNDCLASSW wc{};wc.lpfnWndProc=Wnd;wc.hInstance=module;wc.lpszClassName=Class;
        if(RegisterClassW(&wc)||GetLastError()==ERROR_CLASS_ALREADY_EXISTS)
            hwnd=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,Class,L"",WS_POPUP,0,0,0,0,nullptr,nullptr,module,nullptr);
        const bool sessions=hwnd&&WTSRegisterSessionNotification(hwnd,NOTIFY_FOR_THIS_SESSION);
        locked=!OnInputDesktop();
        sequence=GetClipboardSequenceNumber(); // A fresh opt-in never ingests earlier private content.
        const bool clipboard=sessions&&AddClipboardFormatListener(hwnd);
        if(clipboard)hook=SetWindowsHookExW(WH_KEYBOARD_LL,Keyboard,module,0);
        ready.set_value(hook!=nullptr);
        if(hook){
            MSG m{};
            while(!stopping&&GetMessageW(&m,nullptr,0,0)>0){
                TranslateMessage(&m);DispatchMessageW(&m);
            }
            UnhookWindowsHookEx(hook);hook=nullptr;
        }
        Purge();popup.reset();
        if(clipboard)RemoveClipboardFormatListener(hwnd);
        if(sessions)WTSUnRegisterSessionNotification(hwnd);
        if(hwnd)DestroyWindow(hwnd);
        UnregisterClassW(Class,module);
        listener=nullptr;
        if(com)CoUninitialize();
    }
    ~Worker(){
        if(thread.joinable()){
            stopping=true;
            if(hwnd)PostMessageW(hwnd,StopMessage,0,0);
            thread.join();
        }
    }
};
PasteHistory::PasteHistory()=default;
PasteHistory::~PasteHistory()=default;
bool PasteHistory::Enabled() const {return worker_!=nullptr;}
void PasteHistory::Disable(){worker_.reset();}
void PasteHistory::Configure(const PasteAppearance& value){
    look_=value;
    if(worker_){std::lock_guard lock(worker_->settings);worker_->look=value;}
}
void PasteHistory::SetLimit(int limit){
    limit_=paste::ClampLimit(limit);
    if(worker_)worker_->SetLimit(limit_);
}
void PasteHistory::Clear(){if(worker_)worker_->Clear();}
int PasteHistory::Count()const{return worker_?worker_->Count():0;}
void PasteHistory::SetChanged(std::function<void()> wake){
    changed_=std::move(wake);
    if(worker_){std::lock_guard lock(worker_->settings);worker_->changed=changed_;}
}
bool PasteHistory::Enable(){
    if(Enabled())return true;
    try{
        auto w=std::make_unique<Worker>();w->look=look_;w->retention=limit_;w->changed=changed_;
        std::promise<bool> ready;auto result=ready.get_future();
        w->thread=std::thread(&Worker::Run,w.get(),std::move(ready));
        if(!result.get())return false;
        worker_=std::move(w);return true;
    }catch(...){return false;}
}
} // namespace lume::platform::windows
