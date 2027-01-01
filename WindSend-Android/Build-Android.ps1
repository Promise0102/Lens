# Android 8.0+ release build. No install, ADB, or emulator commands.
param(
    [string]$SdkRoot='',
    [string]$GradlePath='',
    [string]$GradleHome='',
    [string]$OutputPath='',
    [switch]$Offline,
    [switch]$SignExisting,
    [switch]$Unsigned
)
$ErrorActionPreference='Stop'
$base=$PSScriptRoot
if(!$SdkRoot){
    if(Test-Path -LiteralPath "$base\.vendor\sdk\platforms\android-36\android.jar"){$SdkRoot="$base\.vendor\sdk"}
    elseif($env:ANDROID_HOME){$SdkRoot=$env:ANDROID_HOME}
    else{$SdkRoot=Join-Path $env:LOCALAPPDATA 'Android\Sdk'}
}
$SdkRoot=(Resolve-Path -LiteralPath $SdkRoot).Path
$bt=Join-Path $SdkRoot 'build-tools\36.0.0'
if(!(Test-Path -LiteralPath "$SdkRoot\platforms\android-36\android.jar") -or !(Test-Path -LiteralPath "$bt\lib\apksigner.jar")){
    throw 'Install Android SDK platform 36 and build-tools 36.0.0 first.'
}
if(!$GradlePath){
    $cache=Join-Path $HOME '.gradle\wrapper\dists\gradle-9.5.0-bin'
    if(Test-Path -LiteralPath $cache){
        $GradlePath=(Get-ChildItem -LiteralPath $cache -Filter gradle.bat -Recurse|Select-Object -First 1).FullName
    }
    if(!$GradlePath){$GradlePath=Join-Path $base 'gradlew.bat'}
}
$bin=Split-Path (Get-Command javac.exe -ErrorAction Stop).Source
$java=Join-Path $bin 'java.exe'
$identity=Join-Path $env:LOCALAPPDATA 'LumaDeskSigning\WindSend-Android'
$stage=Join-Path $base 'app\build\outputs\apk\release\app-release-unsigned.apk'
if(!$OutputPath){$OutputPath=Join-Path $base 'dist\LumaLink-1.8.2-Android.apk'}
$OutputPath=[IO.Path]::GetFullPath($OutputPath)
if([IO.Path]::GetExtension($OutputPath) -ne '.apk' -or $OutputPath -eq $stage){throw 'Choose a separate APK output.'}
$old=@{}
$variables='ANDROID_HOME','ANDROID_SDK_ROOT','JAVA_HOME','GRADLE_USER_HOME','WINDSEND_ANDROID_STORE_FILE','WINDSEND_ANDROID_STORE_PASSWORD','WINDSEND_ANDROID_KEY_ALIAS','WINDSEND_ANDROID_KEY_PASSWORD','WINDSEND_ANDROID_REQUIRE_RELEASE_SIGNING','KEY_PATH','KEY_STORE_PASSWORD','KEY_PASSWORD','ALIAS'
foreach($name in $variables){$old[$name]=[Environment]::GetEnvironmentVariable($name,'Process')}
function Assert-AndroidStep([string]$label){if($LASTEXITCODE){throw "$label failed ($LASTEXITCODE)"}}
Push-Location -LiteralPath $base
try {
    if(!$SignExisting){
        if(Test-Path -LiteralPath "$base\app\key.properties"){throw 'This script signs separately. Please use an unconfigured source checkout.'}
        foreach($name in $variables){[Environment]::SetEnvironmentVariable($name,$null,'Process')}
        $env:JAVA_HOME=Split-Path $bin
        $env:ANDROID_HOME=$SdkRoot
        $env:ANDROID_SDK_ROOT=$SdkRoot
        if($GradleHome){$env:GRADLE_USER_HOME=(Resolve-Path -LiteralPath $GradleHome).Path}
        else{$env:GRADLE_USER_HOME=Join-Path $base '.vendor\gradle-home'}
        $opts=@(':app:assembleRelease','--no-daemon','--no-configuration-cache','--console=plain')
        if($Offline){$opts+='--offline'}
        & $GradlePath @opts
        Assert-AndroidStep 'Gradle'
    }
    if(!(Test-Path -LiteralPath $stage)){throw 'Unsigned release APK missing.'}
    if($Unsigned){Get-Item -LiteralPath $stage|Select-Object FullName,Length;return}
    if($identity.StartsWith($base+'\',[StringComparison]::OrdinalIgnoreCase)){throw 'Signing files must be outside the source tree.'}
    [void][IO.Directory]::CreateDirectory($identity)
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($OutputPath))
    $store=Join-Path $identity 'release.p12'
    $secret=Join-Path $identity 'release.dpapi'
    $alias='lumalink'
    if((Test-Path -LiteralPath $store) -xor (Test-Path -LiteralPath $secret)){
        throw 'Missing one of the original signing files. Restore the pair under the same Windows account.'
    }
    $context=[Security.Cryptography.DataProtectionScope]::CurrentUser
    $slot='LUMA_ANDROID_'+[guid]::NewGuid().ToString('N')
    try{
        if(!(Test-Path -LiteralPath $store)){
            $bytes=New-Object byte[] 32
            $rng=[Security.Cryptography.RandomNumberGenerator]::Create()
            try{$rng.GetBytes($bytes)}finally{$rng.Dispose()}
            [Environment]::SetEnvironmentVariable($slot,[Convert]::ToBase64String($bytes),'Process')
            [IO.File]::WriteAllBytes($secret,[Security.Cryptography.ProtectedData]::Protect($bytes,$null,$context))
            & "$bin\keytool.exe" -genkeypair -keystore $store -storetype PKCS12 -alias $alias -storepass:env $slot -keyalg RSA -keysize 3072 -validity 10000 -dname 'CN=LumaDesk Local Android, O=LumaDesk' -noprompt
            Assert-AndroidStep 'Keytool'
        }else{
            $bytes=[Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($secret),$null,$context)
            [Environment]::SetEnvironmentVariable($slot,[Convert]::ToBase64String($bytes),'Process')
        }
        $signed=Join-Path $base 'app\build\outputs\apk\release\lumalink-signed.apk'
        & $java -jar "$bt\lib\apksigner.jar" sign --ks $store --ks-key-alias $alias --ks-pass "env:$slot" --key-pass "env:$slot" --v4-signing-enabled false --out $signed $stage
        Assert-AndroidStep 'apksigner sign'
    }finally{
        [Environment]::SetEnvironmentVariable($slot,$null,'Process')
        if($bytes){[Array]::Clear($bytes,0,$bytes.Length)}
    }
    & $java -jar "$bt\lib\apksigner.jar" verify --verbose --print-certs $signed
    Assert-AndroidStep 'apksigner verify'
    & "$bt\zipalign.exe" -c 4 $signed
    Assert-AndroidStep 'zipalign'
    # Classic aapt.exe accepts a relative ASCII path even under a Unicode project root.
    $info=& "$bt\aapt.exe" dump badging 'app\build\outputs\apk\release\lumalink-signed.apk'
    Assert-AndroidStep 'manifest verification'
    if(!($info -match "^package: name='cn\.lumadesk\.windsend'")){throw 'Unexpected application ID.'}
    $info|Select-String '^(package:|sdkVersion:|targetSdkVersion:|application-label:|uses-permission:)'
    [IO.File]::Copy($signed,$OutputPath,$true)
    Get-Item -LiteralPath $OutputPath|Select-Object FullName,Length
    Get-FileHash -LiteralPath $OutputPath|Format-List Hash
}finally{
    foreach($name in $variables){[Environment]::SetEnvironmentVariable($name,$old[$name],'Process')}
    Pop-Location
}
