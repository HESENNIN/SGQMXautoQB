# Copyright © 2026 鹤仙人
param([string]$OutDir = "dist")
$ErrorActionPreference = "Stop"
cargo build --release
if (!(Test-Path $OutDir)) { New-Item -ItemType Directory -Path $OutDir | Out-Null }
$target = Join-Path $OutDir "SanguoQMX-Assistant.exe"
Copy-Item "target\release\sanguo-assistant.exe" $target -Force
Write-Host "Built: $target"
