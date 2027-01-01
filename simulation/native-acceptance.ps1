# Run only the offline data, private-desktop and mock-port fixtures. Do not
# substitute an unfiltered ctest: other suites exercise a user's actual shell.
param([string]$BuildDir, [switch]$RunOnly)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..").Path
if(!$BuildDir){$BuildDir=Join-Path $root 'Lumedesktop-1.1.7\build-artifacts\native-rebuild\release'}
$build=(Resolve-Path -LiteralPath $BuildDir).Path
$cache=Get-Content -LiteralPath "$build\CMakeCache.txt"
if(!($cache -contains 'BUILD_TESTING:BOOL=ON') -or !($cache -contains 'LENS_WEBVIEW_VERIFICATION:BOOL=OFF')){
    throw 'Configure the native-only test build first.'
}
$tests=@(
    'lens-native-manager-test'
    'lume-calendar-controller-test'
    'lume-capture-overlay-test'
    'lume-clock-controller-test'
    'lume-control-center-worker-test'
    'lume-desktop-icons-policy-test'
    'lume-desktop-icons-store-test'
    'lume-desktop-occlusion-test'
    'lume-desktop-service-lifecycle-test'
    'lume-direct-write-text-test'
    'lume-dock-interaction-test'
    'lume-dock-model-test'
    'lume-dock-reflection-test'
    'lume-external-lyrics-test'
    'lume-frame-clock-test'
    'lume-glass-service-test'
    'lume-home-screen-model-test'
    'lume-island-almanac-test'
    'lume-island-clip-store-test'
    'lume-island-lyrics-test'
    'lume-island-media-adapter-test'
    'lume-island-notification-audio-test'
    'lume-island-notification-preferences-test'
    'lume-island-reminder-scheduler-test'
    'lume-island-shape-mask-test'
    'lume-json-settings-codec-test'
    'lume-material-capture-permission-test'
    'lume-music-host-protocol-test'
    'lume-music-library-coordinator-test'
    'lume-music-melody-analysis-test'
    'lume-music-model-test'
    'lume-music-online_lyrics-test'
    'lume-notes-material-selection-test'
    'lume-notes-session-test'
    'lume-organizer-drop-target-test'
    'lume-organizer-interaction-test'
    'lume-organizer-model-test'
    'lume-organizer-motion-test'
    'lume-original_window_layout-test'
    'lume-page_bridge-test'
    'lume-performance-metrics-test'
    'lume-performance-view-test'
    'lume-private-messages-test'
    'lume-radial-annular_region-test'
    'lume-radial-menu-test'
    'lume-radial-page_protocol-test'
    'lume-reminder-ledger-test'
    'lume-screen_fit-test'
    'lume-screenshot-model-test'
    'lume-screenshot-render-test'
    'lume-service-container-test'
    'lume-taskbar-controller-test'
    'lume-taskbar-payload-test'
    'lume-taskbar-session-test'
    'lume-taskbar-store-test'
    'lume-todo-board-test'
    'lume-ui-integrity-test'
    'lume-widget-canvas-test'
    'lume-widget-preferences-test'
    'lume-widget-service-test'
    'lume-window-layer-policy-test'
    'lume-window-service-test'
)
if(!$RunOnly){
    & cmake --build $build --target LumeShell LumeIconHost lume-performance-session-test @tests --parallel 4
    if($LASTEXITCODE){throw 'Native test build failed'}
}
$beforeTemp=$env:TEMP
$beforeTmp=$env:TMP
$folder=Join-Path ([IO.Path]::GetTempPath()) ('Lens-NativeChecks-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($folder)
try{
    $env:TEMP=$folder
    $env:TMP=$folder
    $filter='^('+($tests -join '|')+')$'
    $list=& ctest --test-dir $build -R $filter --show-only=json-v1
    if($LASTEXITCODE){throw 'Cannot list tests'}
    $selected=($list|ConvertFrom-Json).tests.name
    if($selected.Count -ne $tests.Count -or (Compare-Object $tests $selected)){throw 'Test inventory incomplete'}
    & ctest --test-dir $build --output-on-failure -j 1 --no-tests=error -R $filter
    if($LASTEXITCODE){throw 'Native tests failed'}
    & "$build\lume-performance-session-test.exe" --settings-only
    if($LASTEXITCODE){throw 'Isolated panel settings test failed'}
}finally{
    $env:TEMP=$beforeTemp
    $env:TMP=$beforeTmp
    if(![IO.Directory]::EnumerateFileSystemEntries($folder).GetEnumerator().MoveNext()){
        [IO.Directory]::Delete($folder,$false)
    }
}
