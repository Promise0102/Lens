# Probe the public attribute only on a fixture-owned top-level HWND hosted
# by a newly created, non-input desktop. A second copy of the same temporary
# executable operates on that same window. Never switch or enumerate desktops.
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$project\toolchain\env.ps1"){. "$project\toolchain\env.ps1"}
$test=Join-Path $PSScriptRoot ('isolated-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $test | Out-Null
Push-Location -LiteralPath $test
try {
    @'
#include <windows.h>
#include <dwmapi.h>
#include <cstdio>
#include <thread>
#include <array>
#include <cwchar>
#include <cstdlib>
bool isolated(const wchar_t* expected) {
    BOOL input = TRUE;
    DWORD cb = 0;
    wchar_t name[128]{};
    const auto desktop = GetThreadDesktop(GetCurrentThreadId());
    return desktop && GetUserObjectInformationW(desktop,UOI_IO,&input,sizeof(input),&cb) &&
        !input && GetUserObjectInformationW(desktop,UOI_NAME,name,sizeof(name),&cb) &&
        !wcscmp(name,expected);
}
bool owner(HWND window,DWORD parent,const wchar_t* name) {
    if(!isolated(name))return false;
    DWORD id=0;
    const DWORD tid=GetWindowThreadProcessId(window,&id);
    if(!tid||id!=parent){std::printf("owner mismatch tid=%lu, pid=%lu, expected=%lu, err=%lu\n",tid,id,parent,GetLastError());return false;}
    // GetThreadDesktop does not provide a handle for a foreign thread.
    // The child's FindWindow search is confined to its verified non-input
    // desktop. Verify the private name, class, exact HWND and owner PID.
    if(id!=GetCurrentProcessId())return FindWindowW(L"STATIC",name)==window;
    auto desk=GetThreadDesktop(tid);
    wchar_t actual[128]{};
    DWORD length=0;
    BOOL input=TRUE;
    const bool check=desk && GetUserObjectInformationW(desk,UOI_IO,&input,sizeof(input),&length) &&
        !input && GetUserObjectInformationW(desk,UOI_NAME,actual,sizeof(actual),&length) &&
        !wcscmp(actual,name);
    if(!check)std::printf("Target desktop check failed desk=%p input=%d err=%lu\n",static_cast<void*>(desk),input,GetLastError());
    return check;
}
void probe(HWND window,DWORD parent,const wchar_t* name) {
    if(!owner(window,parent,name)){std::puts("SKIP: isolation lost");return;}
    DWORD value=0xffffffffu;
    auto hr=DwmGetWindowAttribute(window,DWMWA_SYSTEMBACKDROP_TYPE,&value,sizeof(value));
    std::printf("Get initial hr=0x%08lX value=%ld\n",static_cast<unsigned long>(hr),static_cast<long>(value));
    for(DWORD choice:std::array<DWORD,3>{2,3,4}) {
        if(!owner(window,parent,name)) {std::puts("SKIP: isolation lost");return;}
        auto set=DwmSetWindowAttribute(window,DWMWA_SYSTEMBACKDROP_TYPE,&choice,sizeof(choice));
        value=0xffffffffu;
        auto read=DwmGetWindowAttribute(window,DWMWA_SYSTEMBACKDROP_TYPE,&value,sizeof(value));
        std::printf("Set %lu hr=0x%08lX; Get hr=0x%08lX value=%ld\n",choice,static_cast<unsigned long>(set),
            static_cast<unsigned long>(read),static_cast<long>(value));
    }
}
int child(const wchar_t* name,const wchar_t* handle,const wchar_t* creator) {
    if(wcsncmp(name,L"LumaBackdropProbe-",18)!=0||!isolated(name))return 11;
    const HWND target=reinterpret_cast<HWND>(static_cast<UINT_PTR>(wcstoull(handle,nullptr,10)));
    const DWORD parent=wcstoul(creator,nullptr,10);
    if(!target||!parent||GetCurrentProcessId()==parent||!owner(target,parent,name))return 12;
    wchar_t own[1024]{},host[1024]{};
    const auto selfLength=GetModuleFileNameW(nullptr,own,ARRAYSIZE(own));
    DWORD length=ARRAYSIZE(host);
    HANDLE writer=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,parent);
    if(!writer)return 13;
    const BOOL valid=QueryFullProcessImageNameW(writer,0,host,&length);
    CloseHandle(writer);
    if(!valid||!selfLength||selfLength>=ARRAYSIZE(own)||selfLength!=length||_wcsicmp(own,host))return 14;
    std::printf("Cross-process child %lu -> owner %lu, UOI_IO=false\n",GetCurrentProcessId(),parent);
    probe(target,parent,name);
    return 0;
}
void run(HDESK desk,wchar_t* name) {
    if(!SetThreadDesktop(desk) || !isolated(name)){std::puts("SKIP: isolation not established");return;}
    const auto window = CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,L"STATIC",name,
        WS_OVERLAPPEDWINDOW,0,0,320,200,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
    if(!window) {std::puts("SKIP: window could not be created");return;}
    struct Cleanup { HWND h; ~Cleanup(){DestroyWindow(h);} } cleanup{window};
    const DWORD pid=GetCurrentProcessId();
    if(!owner(window,pid,name)){std::puts("SKIP: isolated ownership check failed");return;}
    ShowWindow(window,SW_SHOWNOACTIVATE);
    UpdateWindow(window);
    std::printf("Private desktop UOI_IO=false; owned Win32 top-level window PID=%lu\n",pid);
    probe(window,pid,name);
    DWORD reset=0;
    if(!owner(window,pid,name)||FAILED(DwmSetWindowAttribute(window,DWMWA_SYSTEMBACKDROP_TYPE,&reset,sizeof(reset))))return;
    std::fflush(stdout);
    wchar_t exe[1024]{},line[1500]{};
    DWORD count=GetModuleFileNameW(nullptr,exe,ARRAYSIZE(exe));
    if(!count||count>=ARRAYSIZE(exe))return;
    swprintf_s(line,L"\"%ls\" --child %ls %llu %lu",exe,name,
        static_cast<unsigned long long>(reinterpret_cast<UINT_PTR>(window)),pid);
    STARTUPINFOW si{};
    si.cb=sizeof(si);si.lpDesktop=name;si.dwFlags=STARTF_USESHOWWINDOW;si.wShowWindow=SW_HIDE;
    PROCESS_INFORMATION proc{};
    if(!CreateProcessW(exe,line,nullptr,nullptr,TRUE,0,nullptr,nullptr,&si,&proc)){
        std::printf("SKIP: CreateProcess failed %lu\n",GetLastError());return;
    }
    CloseHandle(proc.hThread);
    while(WaitForSingleObject(proc.hProcess,20)==WAIT_TIMEOUT) {
        MSG message{};
        while(PeekMessageW(&message,window,0,0,PM_REMOVE))DispatchMessageW(&message);
    }
    DWORD result=~0u;
    GetExitCodeProcess(proc.hProcess,&result);
    CloseHandle(proc.hProcess);
    std::printf("Child status %lu\n",result);
    if(!owner(window,pid,name))return;
    DWORD value=0xffffffffu;
    auto hr=DwmGetWindowAttribute(window,DWMWA_SYSTEMBACKDROP_TYPE,&value,sizeof(value));
    std::printf("Owner readback hr=0x%08lX value=%ld\n",static_cast<unsigned long>(hr),static_cast<long>(value));
}
int wmain(int argc,wchar_t** argv) {
    if(argc==5&&!wcscmp(argv[1],L"--child"))return child(argv[2],argv[3],argv[4]);
    if(argc!=1)return 15;
    wchar_t name[128]{};
    swprintf_s(name,L"LumaBackdropProbe-%lu-%llu",GetCurrentProcessId(),GetTickCount64());
    HDESK desktop=CreateDesktopW(name,nullptr,nullptr,0,
        DESKTOP_CREATEWINDOW|DESKTOP_READOBJECTS|DESKTOP_WRITEOBJECTS,nullptr);
    if(!desktop){ std::printf("SKIP: CreateDesktop failed %lu\n",GetLastError());return 0; }
    std::thread worker(run,desktop,name);
    worker.join();
    CloseDesktop(desktop);
}
'@ | Set-Content -LiteralPath (Join-Path $test 'probe.cpp') -Encoding ascii
    & cl.exe /nologo /W4 /WX /EHsc /std:c++17 /MT /O2 /DNOMINMAX /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0A00 probe.cpp /Fe:probe.exe /link user32.lib dwmapi.lib
    if($LASTEXITCODE){throw 'Probe compilation failed.'}
    & .\probe.exe
    if($LASTEXITCODE){throw 'Probe failed.'}
} finally {
    Pop-Location
    foreach($name in 'probe.obj','probe.exe','probe.cpp'){
        $item=Join-Path $test $name
        if(Test-Path -LiteralPath $item){Remove-Item -LiteralPath $item}
    }
    [IO.Directory]::Delete($test,$false)
}
