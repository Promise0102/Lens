$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..\WindSend-Android").Path
$cache=Join-Path $root '.vendor\gradle-home\caches\modules-2\files-2.1'
$homeCache=Join-Path $HOME '.gradle\caches\modules-2\files-2.1'
$tests=Join-Path $root 'app\src\test\kotlin\com\doraemon\windsend\sync'
$main=Join-Path $root 'app\src\main\kotlin\com\doraemon\windsend\sync'
$compiled=Join-Path $root 'app\build\intermediates\built_in_kotlinc\release\compileReleaseKotlin\classes'
$output=Join-Path $PSScriptRoot 'classes'
New-Item -ItemType Directory -Path $output -Force|Out-Null
function Find-CachedLibrary([string]$artifact){
    foreach($base in $cache,$homeCache){
        $where=Join-Path $base $artifact
        if(Test-Path -LiteralPath $where){
            $jar=Get-ChildItem -LiteralPath $where -Recurse -Filter '*.jar' -File | Where-Object {$_.Name -notmatch '(javadoc|sources)\.jar$'}|Select-Object -First 1
            if($jar){return $jar.FullName}
        }
    }
    throw "Missing cached dependency $artifact"
}
$stdlib=Find-CachedLibrary 'org.jetbrains.kotlin\kotlin-stdlib\2.4.20'
$ann=Find-CachedLibrary 'org.jetbrains\annotations\13.0'
$compiler=@(
    $stdlib
    $ann
    Find-CachedLibrary 'org.jetbrains.kotlin\kotlin-compiler-embeddable\2.4.20'
    Find-CachedLibrary 'org.jetbrains.kotlin\kotlin-script-runtime\2.4.20'
    Find-CachedLibrary 'org.jetbrains.kotlin\kotlin-daemon-embeddable\2.4.20'
    Find-CachedLibrary 'org.jetbrains.kotlin\kotlin-build-tools-api\2.4.20'
    Find-CachedLibrary 'org.jetbrains.kotlin\kotlin-reflect\1.6.10'
    Find-CachedLibrary 'org.jetbrains.kotlinx\kotlinx-coroutines-core-jvm\1.8.0'
) -join ';'
$classpath=@(
    $compiled
    "$root\core\protocol\build\libs\protocol.jar"
    "$root\core\diagnostics\build\libs\diagnostics.jar"
    "$root\.vendor\sdk\platforms\android-36\android.jar"
    $stdlib
    $ann
    Find-CachedLibrary 'org.jetbrains.kotlinx\kotlinx-coroutines-core-jvm\1.11.0'
    Find-CachedLibrary 'org.jetbrains.kotlinx\kotlinx-serialization-core-jvm\1.11.0'
    Find-CachedLibrary 'org.jetbrains.kotlinx\kotlinx-serialization-json-jvm\1.11.0'
    Find-CachedLibrary 'junit\junit\4.13.2'
    Find-CachedLibrary 'org.hamcrest\hamcrest-core\1.3'
) -join ';'
& java.exe -Xmx640m -cp $compiler org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -no-stdlib -no-reflect -jvm-target 17 "-Xfriend-paths=$compiled" -classpath $classpath -d $output "$main\ClipboardSyncController.kt" "$main\ClipboardSyncStore.kt" "$main\SyncClipboardVisit.kt" "$main\AndroidClipboardSyncAdapter.kt" "$tests\FakeClipboard.kt" "$tests\ClipboardSyncControllerTest.kt"
if($LASTEXITCODE){throw "Local Kotlin test compilation failed"}
& java.exe -Xmx320m -cp "$output;$classpath" org.junit.runner.JUnitCore com.doraemon.windsend.sync.ClipboardSyncControllerTest
if($LASTEXITCODE){throw "ClipboardSyncControllerTest failed"}
