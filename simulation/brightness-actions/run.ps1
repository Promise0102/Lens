# Build only the real UI and event path. Replace its environment at compile
# time with an in-memory renderer and fake worker. Never invoke the real shell.
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$project\toolchain\env.ps1"){. "$project\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$project\Lumedesktop-1.1.7\native-rebuild").Path
$lib=(Resolve-Path -LiteralPath "$project\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release").Path
$cc=Join-Path $native 'platform\windows\control_center'
$src=Get-Content -Raw -Encoding utf8 -LiteralPath "$cc\control_center_window.cpp"
$hdr=(Get-Content -Raw -Encoding utf8 -LiteralPath "$cc\control_center_window.h").Replace('private:','public:')
function Slice-PanelText([string]$Text,[string]$Left,[string]$Right) {
    $a=$Text.IndexOf($Left,[StringComparison]::Ordinal)
    if($a -lt 0){throw "Missing source anchor $Left"}
    $b=$Text.IndexOf($Right,$a,[StringComparison]::Ordinal)
    if($b -le $a){throw "Missing source anchor $Right"}
    return $Text.Substring($a,$b-$a)
}
# No actual workers, settings protocol launch, input observer, display
# enumeration, hotkeys, audio/network or physical monitor access in this binary.
$src=$src.Substring(0,$src.IndexOf('ControlCenterWindow::ControlCenterWindow()'))+"} // namespace"
$src=$src.Replace('#include "platform/windows/control_center/control_center_window.h"',$hdr)
$src=$src.Replace((Slice-PanelText $src 'nlohmann::json Choices(' '// Windows settings pages'),'')
$src=$src.Replace((Slice-PanelText $src 'bool LaunchSettings(' 'const wchar_t* SettingsUri('),"bool LaunchSettings(HWND,const wchar_t*){throw std::runtime_error(""no real settings"");}"+[Environment]::NewLine)
$src=$src.Replace((Slice-PanelText $src 'struct Worker {' '}  // namespace'),'')
$src=$src.Replace((Slice-PanelText $src '    static bool Contains(' '    void BindWorker('),"    void WatchOutside(){} void StopWatchingOutside(){}"+[Environment]::NewLine)
$src=$src.Replace((Slice-PanelText $src '    void ReadAccessoryPower(' '    bool Prewarm('),"    void ReadAccessoryPower(bool=false,bool=false){}"+[Environment]::NewLine)
$src=$src.Replace((Slice-PanelText $src '    void Place(' '    int HitAt('),"    void Place(){} bool UpdateMaterial(){return false;}"+[Environment]::NewLine)
$src=$src.Replace((Slice-PanelText $src '    void ClosePassword(' '    void Activate('),"    void ClosePassword(){} void Password(const std::string&){throw std::runtime_error(""no password UI"");}"+[Environment]::NewLine)
$src=$src.Replace((Slice-PanelText $src '    void StartMaterialTimers(' '    void Close(){'),'')
$src=$src.Replace((Slice-PanelText $src '    bool Show(){' '    static LRESULT CALLBACK Proc('),'')
$src=$src.Replace('ShowWindow(window,SW_HIDE);','').Replace('ForgetAcrylicWindow(window);','').Replace('material.Detach();','')
$src=$src.Replace('return surface.Present(window,lastFrame,nullptr,static_cast<BYTE>(std::clamp(opacity,0.f,1.f)*255));','return true;')
$src=$src.Replace('GetWindowLongPtrW(hwnd,GWLP_USERDATA)','reinterpret_cast<LONG_PTR>(hwnd)')
$src=$src.Replace('GetClientRect(window,&client);','client={0,0,372,PanelHeight()};')
$src=$src.Replace('if(window)ConfigureRoundedWindow(window,Radius()*Dpi()/96.f,true);','')
$src=$src.Replace('return window?GetDpiForWindow(window):GetDpiForSystem();','return 96;')
$src=$src.Replace('SetCapture(hwnd);','').Replace('ReleaseCapture();','(void)0;').Replace('GetCapture()','nullptr').Replace('ScreenToClient(','fixture::LocalPoint(').Replace('GetKeyState(','fixture::KeyState(').Replace('GetCursorPos(','fixture::Cursor(')
$src=$src.Replace('SetTimer(','fixture::SetClock(').Replace('KillTimer(','fixture::StopClock(').Replace('PostMessageW(','fixture::IgnorePost(')
if ($src -match 'SetWindowsHook|SendInput|cc::SetBrightness|cc::Read\(|cc::ReadPower|CreateWindowExW|GetDisplayConfig|GetPhysicalMonitors|GetCursorPos|SetCapture\(|ShellExecuteExW|ShowWindow\(|SetForegroundWindow\(|return surface.Present\(window,lastFrame') {throw 'Fixture must not retain device or desktop interaction.'}
$images=Slice-PanelText (Get-Content -Raw -Encoding utf8 -LiteralPath "$project\simulation\render-card.in") 'void Check(' 'struct Sample {'
$build=Join-Path $PSScriptRoot ('run-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $build |Out-Null
try{
    [IO.File]::WriteAllText("$build\isolated-panel.inl",$src,[Text.UTF8Encoding]::new($false))
    [IO.File]::WriteAllText("$build\image-writer.inl",$images,[Text.UTF8Encoding]::new($false))
    $line=(Select-String -LiteralPath "$lib\build.ninja" -Pattern '^build (?:Lens|LumaDesk)\.exe:' -Context 0,3).Context.PostContext[2]
    $refs=($line -replace '^  LINK_LIBRARIES = ','').Trim() -split '\s+'
    Push-Location $lib
    try {
        & cl.exe /nologo /DWIN32 /D_WINDOWS /EHsc /O2 /std:c++17 /MT /utf-8 /DNOMINMAX /DUNICODE /DWIN32_LEAN_AND_MEAN /DWINVER=0x0A00 /D_CRT_SECURE_NO_WARNINGS /D_UNICODE /D_WIN32_WINNT=0x0A00 "/I$native" "/I$build" "/Fo:$build\fixture.obj" "/Fe:$build\fixture.exe" "$PSScriptRoot\fixture.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
        if ($LASTEXITCODE){throw 'Build failed'}
    } finally {Pop-Location}
    Push-Location $PSScriptRoot
    try { & "$build\fixture.exe";if($LASTEXITCODE){throw 'Brightness fixture failed'} }
    finally {Pop-Location}
} finally {
    foreach ($leaf in 'fixture.exe','fixture.obj','isolated-panel.inl','image-writer.inl') {
        $p=Join-Path $build $leaf
        if (Test-Path -LiteralPath $p){Remove-Item -LiteralPath $p}
    }
    [IO.Directory]::Delete($build,$false)
}
