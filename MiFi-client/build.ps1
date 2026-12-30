param([switch]$Fixture)
$ErrorActionPreference='Stop'
Set-Location -LiteralPath $PSScriptRoot
$version='1.0.3537.50'
$hash='5EA526BBD728ADDA0DA4D31219267E96460494A427E4894C4E09D9F320F4B9AA'
$fx=Join-Path $env:windir 'Microsoft.NET\Framework64\v4.0.30319'
$csc=Join-Path $fx 'csc.exe'
$web='vendor\webview'
$net="$web\lib\net462"
$out=if ($Fixture) {'tests\bin'} else {'dist'}
New-Item -ItemType Directory -Force -Path 'vendor',$out | Out-Null
if (!(Test-Path -LiteralPath 'vendor\webview.zip')) {
    $source="https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$version/microsoft.web.webview2.$version.nupkg"
    Invoke-WebRequest -Uri $source -OutFile 'vendor\webview.zip' -UseBasicParsing
}
if ((Get-FileHash -LiteralPath 'vendor\webview.zip' -Algorithm SHA256).Hash -ne $hash) { throw 'Unexpected NuGet archive checksum' }
if (!(Test-Path -LiteralPath "$net\Microsoft.Web.WebView2.Wpf.dll")) {
    Expand-Archive -LiteralPath 'vendor\webview.zip' -DestinationPath $web -Force
}
if (!(Test-Path -LiteralPath 'src\mifi.ico')) { & '.\src\make-icon.ps1' }
if ((Test-Path 'tools\pack-preview.mjs') -and (Test-Path 'upstream\web\dist\index.html')) {
    & node.exe tools\pack-preview.mjs
    if ($LASTEXITCODE -ne 0) { throw 'Preview pack failed' }
}
if (!(Test-Path 'vendor\preview.json')) { throw 'Build upstream/web first. See README.md.' }
Add-Type -AssemblyName System.IO.Compression
$stream=[IO.File]::Create((Join-Path $PSScriptRoot 'vendor\preview-assets.zip'))
try {
    $bundle=[IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create)
    try {
        $entries=Get-Content -LiteralPath 'vendor\preview.json' -Raw -Encoding UTF8 | ConvertFrom-Json
        foreach ($item in $entries.PSObject.Properties) {
            $name=if($item.Name -eq '/'){'index.html'}else{$item.Name.TrimStart('/')}
            $entry=$bundle.CreateEntry($name,[IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime=[DateTimeOffset]::new(2000,1,1,0,0,0,[TimeSpan]::Zero)
            $part=$entry.Open()
            try {
                $data=[Text.Encoding]::UTF8.GetBytes([string]$item.Value)
                $part.Write($data,0,$data.Length)
            } finally {$part.Dispose()}
        }
    } finally { $bundle.Dispose() }
} finally { $stream.Dispose() }
$opts=@('/nologo','/optimize+','/target:winexe','/platform:x64','/codepage:65001',
    "/out:$out\WiFi.exe",'/win32manifest:src\app.manifest','/win32icon:src\mifi.ico',
    '/r:System.dll','/r:System.Core.dll','/r:System.Windows.Forms.dll','/r:System.Xaml.dll',
    '/r:System.Drawing.dll','/r:System.Web.Extensions.dll','/r:System.IO.Compression.dll',
    '/resource:vendor\preview-assets.zip,preview-assets.zip','/resource:vendor\preview-notices.txt,Notices',
    '/r:System.Xml.dll',"/r:$fx\WPF\WindowsBase.dll","/r:$fx\WPF\PresentationCore.dll","/r:$fx\WPF\PresentationFramework.dll",
    "/resource:$web\runtimes\win-x64\native\WebView2Loader.dll,WebView2Loader.dll",
    "/resource:$web\LICENSE.txt,WebViewLicense","/resource:$web\NOTICE.txt,WebViewNotice")
foreach ($lib in 'Core','Wpf') {
    $name="Microsoft.Web.WebView2.$lib.dll"
    $opts+="/r:$net\$name"
    $opts+="/resource:$net\$name,$name"
}
foreach ($name in 'Shell.xaml','router.xaml','compact.css','glass.css','navigation.js','snapshot.js','mifi.ico') {
    $opts+="/resource:src\$name,$name"
}
if ($Fixture) { $opts+='/define:FIXTURE' }
& $csc @opts 'src\Bootstrap.cs' 'src\Settings.cs' 'src\Shell.cs' 'src\Preview.cs' 'src\CardLink.cs' 'src\CardSession.cs' 'src\CardValues.cs' 'src\CardTransport.cs' 'src\BackgroundCard.cs'
if ($LASTEXITCODE -ne 0) { throw 'C# build failed' }
Copy-Item -LiteralPath "$web\LICENSE.txt" -Destination "$out\WebView2-LICENSE.txt" -Force
Copy-Item -LiteralPath "$web\NOTICE.txt" -Destination "$out\WebView2-NOTICE.txt" -Force
Copy-Item -LiteralPath 'vendor\preview-notices.txt' -Destination "$out\OpenSource.txt" -Force
Copy-Item -LiteralPath 'upstream\LICENSE' -Destination "$out\LICENSE.txt" -Force
Get-Item -LiteralPath "$out\WiFi.exe" | Select-Object FullName,Length,LastWriteTime

