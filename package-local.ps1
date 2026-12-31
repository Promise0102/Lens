param([string]$ExistingLume='D:\Lume',[string]$OutputRoot=$PSScriptRoot)
$ErrorActionPreference='Stop'
$base=$PSScriptRoot
$source=Join-Path $base 'Lumedesktop-1.1.7'
$compiled=Join-Path $source 'build-artifacts\native-rebuild\release'
$dest=Join-Path $OutputRoot 'Lens'
$client=Join-Path $base 'MiFi-client'
if((Test-Path -LiteralPath "$dest\Plugins") -or (Test-Path -LiteralPath "$dest\licenses\LICENSE-LyricsIslandBNCM.txt") -or
    (Test-Path -LiteralPath "$dest\Glass\Windhawk\windhawk-ui.exe") -or (Test-Path -LiteralPath "$dest\Glass\Windhawk\ModsRuntime") -or
    (Get-ChildItem -LiteralPath "$dest\Glass" -File -Filter '*.wh.cpp' -ErrorAction SilentlyContinue)){throw 'Select a clean staging folder without retired files.'}
# Never merge removed assets back into an older payload.
foreach ($leaf in 'ui','ui-recovery') {
    if (Test-Path -LiteralPath (Join-Path $dest $leaf)) { throw 'Use a clean staging directory without previous UI assets.' }
}
New-Item -ItemType Directory -Force -Path $dest,"$dest\WiFi","$dest\licenses" | Out-Null
foreach ($leaf in @('Lens.exe','LumeIconHost.exe','LumeGlass.dll','LumeGlass.NOTICE',
  'LumeMinimizeHost32.exe','LumeMinimizeHook32.dll','LumeMinimizeHost64.exe','LumeMinimizeHook64.dll',
  'LumeMinimize.NOTICE.md','LumeMinimize.SOURCES.md','WebView2Loader.dll','WebView2-LICENSE.txt','WebView2-NOTICE.txt')) {
    Copy-Item -LiteralPath (Join-Path $compiled $leaf) -Destination $dest -Force
}
foreach ($leaf in 'ui','ui-recovery','taskbar-runtime','Brim') {
    $name=if($leaf -eq 'ui-recovery'){'ui'}else{$leaf}
    $target=Join-Path $dest $leaf
    New-Item -ItemType Directory -Path $target -Force | Out-Null
    Get-ChildItem -LiteralPath (Join-Path $compiled $name) -Force | Copy-Item -Destination $target -Recurse -Force
}
foreach($arch in 'x64','arm64'){
    if(!(Test-Path -LiteralPath "$dest\taskbar-runtime\$arch\LensTaskbar.exe") -or (Test-Path -LiteralPath "$dest\taskbar-runtime\$arch\LumeTaskbarCore.exe")){throw 'Check taskbar branding in the build output'}
}
Copy-Item -LiteralPath "$source\LICENSE","$source\THIRD-PARTY.md","$base\docs\THIRD-PARTY-NOTICES.txt","$source\SOURCE-REVISION.txt","$base\使用说明.md" -Destination $dest -Force
Copy-Item -LiteralPath "$source\native-rebuild\packaging\Lume-Prism.ico" -Destination "$dest\Lens.ico" -Force
Get-ChildItem -LiteralPath "$source\native-rebuild\licenses" | Copy-Item -Destination "$dest\licenses" -Recurse -Force
$batterySource=Join-Path $source 'native-rebuild\vendor\wireless-battery'
Copy-Item -LiteralPath "$batterySource\LICENSE" -Destination "$dest\licenses\wireless-battery-LICENSE.txt" -Force
Copy-Item -LiteralPath "$batterySource\SOURCES.md" -Destination "$dest\licenses\wireless-battery-SOURCES.md" -Force
foreach ($leaf in 'WidgetUI-LICENSE.txt','WidgetUI-SOURCES.md') {
    $file=Join-Path $ExistingLume $leaf
    if(Test-Path -LiteralPath $file) {Copy-Item -LiteralPath $file -Destination $dest -Force}
}
foreach ($leaf in 'WiFi.exe','LICENSE.txt','OpenSource.txt','WebView2-LICENSE.txt','WebView2-NOTICE.txt') {
    Copy-Item -LiteralPath "$client\dist\$leaf" -Destination "$dest\WiFi" -Force
}
Copy-Item -LiteralPath "$client\README.md" -Destination "$dest\WiFi" -Force
$link=Join-Path $dest 'Link'
$upstream=Join-Path $base 'third-party\WindSend-1.8.1'
$drop=Join-Path $base 'LumaDrop\dist\LumaDrop.exe'
$apk=Join-Path $base 'WindSend-Android\dist\LumaLink-1.8.1-Android.apk'
if((Get-FileHash -LiteralPath "$upstream\WindSend-S-Rust.exe").Hash -ne '264032B4F245808FFD9AF9197CA31C86B179C5BCD8C80A3DC589559745F42BB4'){throw 'Unexpected WindSend client'}
if((Get-FileHash -LiteralPath "$upstream\icon-192.png").Hash -ne '270072B2E2D1F1949D6AE50763F277D90395A7DC3F48F7964266A76F99B73E9F'){throw 'Unexpected WindSend icon'}
$compiledPin=Get-Content -LiteralPath "$source\native-rebuild\apps\shell\drop_hash.h" -Raw
if($compiledPin -notmatch (Get-FileHash -LiteralPath $drop).Hash){throw 'File transfer component has not been pinned'}
New-Item -ItemType Directory -Path "$link\Android" -Force |Out-Null
Copy-Item -LiteralPath "$upstream\WindSend-S-Rust.exe","$upstream\icon-192.png",$drop -Destination $link -Force
Copy-Item -LiteralPath $apk -Destination "$link\Android" -Force
Copy-Item -LiteralPath "$upstream\LICENSE.txt" -Destination "$dest\licenses\WindSend-MIT.txt" -Force
Copy-Item -LiteralPath "$upstream\SOURCES.md" -Destination "$dest\licenses\WindSend-SOURCES.md" -Force
Copy-Item -LiteralPath "$base\LumaDrop\Go-LICENSE.txt" -Destination "$dest\licenses\Go-LICENSE.txt" -Force
foreach($unsafe in 'config.yaml','tls','logs','phones.json'){
    if(Test-Path -LiteralPath "$link\$unsafe"){throw 'Use a clean output directory without pairing or session data.'}
}
& "$base\prepare-explorer-glass.ps1" -VerifyOnly
$glass=Join-Path $base 'third-party\ExplorerGlass'
$glassDest=Join-Path $dest 'Glass'
if(Test-Path -LiteralPath "$glassDest\Windhawk\AppData\userprofile.json"){throw 'Select a clean staging folder, not a live installation.'}
New-Item -ItemType Directory -Path "$glassDest\Windhawk" -Force |Out-Null
Get-ChildItem -LiteralPath "$glass\Windhawk" | Copy-Item -Destination "$glassDest\Windhawk" -Recurse -Force
foreach($leaf in 'README.md','Zen-LICENSE.txt','Windhawk-LICENSE.txt') {
    Copy-Item -LiteralPath (Join-Path $glass $leaf) -Destination $glassDest -Force
}
$glassMods=Join-Path $glassDest 'Windhawk\AppData\Engine\Mods'
$expectedMods=@('local@zen-explorer-styler.ini','local@zen-startmenu-acrylic.ini',
    'local@zen-notificationcenter-acrylic.ini','local@windows-11-settings-styler-fork.ini')
$actualMods=@(Get-ChildItem -LiteralPath $glassMods -File -Filter '*.ini' -Force | ForEach-Object Name)
if($actualMods.Count -ne 4 -or (Compare-Object -ReferenceObject $expectedMods -DifferenceObject $actualMods -CaseSensitive)){
    throw 'Expected exactly four bundled Windhawk styles. Use a clean release staging folder.'
}
$runtimeFiles=@(Get-ChildItem -LiteralPath "$glassDest\Windhawk" -File -Recurse -Force)
if($runtimeFiles.Count -ne 31 -or (Test-Path -LiteralPath "$glassDest\Windhawk\windhawk-ui.exe") -or
   (Get-ChildItem -LiteralPath "$glassDest\Windhawk" -Filter 'windhawk-mod*.exe' -File) -or
   (Test-Path -LiteralPath "$glassDest\Windhawk\ModsRuntime") -or
   (Get-ChildItem -LiteralPath "$glassMods\32" -File -ErrorAction SilentlyContinue)){throw 'Unexpected system glass runtime files.'}
foreach ($part in 'libc++.whl','libunwind.whl','windhawk-mod-shim.dll') {
    if(!(Test-Path -LiteralPath "$glassMods\64\$part" -PathType Leaf)){throw "Missing runtime part 64/$part"}
}
Write-Output $dest

