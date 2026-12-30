$ErrorActionPreference='Stop'
& node.exe (Join-Path $PSScriptRoot '..\tools\make-icon.cjs')
if ($LASTEXITCODE -ne 0) { throw 'Install sharp to rebuild the icon, or keep the bundled ICO.' }