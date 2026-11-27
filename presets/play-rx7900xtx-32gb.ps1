<#
.SYNOPSIS
    Launches (or pre-warms shaders/pipelines for) VIctory with tested RX 7900 XTX + 32 GB DDR4 settings
    (including Memory Stack Groups A-D: allocator trim, slot eviction, bindless feedback, and GPU detile).
.EXAMPLE
    .\presets\play-rx7900xtx-32gb.ps1 -VictoryExe .\target\release\victory.exe -GameExe D:\Games\GTA6\game_scarlett_master.exe -FidelityFxDir .\fidelityfx -WarmOnly
.EXAMPLE
    .\presets\play-rx7900xtx-32gb.ps1 -VictoryExe .\target\release\victory.exe -GameExe D:\Games\GTA6\game_scarlett_master.exe -FidelityFxDir .\fidelityfx -Mode 1440p-quality
#>
param(
    [Parameter(Mandatory)][string]$VictoryExe,
    [Parameter(Mandatory)][string]$GameExe,
    [Parameter(Mandatory)][string]$FidelityFxDir,
    [string]$CacheDir = (Join-Path (Split-Path $PSScriptRoot -Parent) "cache"),
    [string]$DataDir = (Join-Path (Split-Path $PSScriptRoot -Parent) "data"),
    [ValidateSet("1080p-native", "1080p-quality", "1440p-quality", "1440p-performance")]
    [string]$Mode = "1440p-quality",
    [string]$Adapter = "RX 7900 XTX",
    [ValidateSet("warn", "info")][string]$LogLevel = "warn",
    [switch]$NoWaitResident,
    [switch]$WarmOnly
)

$ErrorActionPreference = "Stop"

$VictoryExe = (Resolve-Path $VictoryExe).Path
$GameExe = (Resolve-Path $GameExe).Path
$GameDir = Split-Path $GameExe -Parent
$FidelityFxDir = (Resolve-Path $FidelityFxDir).Path

New-Item -ItemType Directory -Force $CacheDir, $DataDir | Out-Null
$CacheDir = (Resolve-Path $CacheDir).Path
$DataDir = (Resolve-Path $DataDir).Path

$modeMap = @{
    "1080p-native"      = @{ Output = "1920x1080"; Preset = "native" }
    "1080p-quality"     = @{ Output = "1920x1080"; Preset = "quality" }
    "1440p-quality"     = @{ Output = "2560x1440"; Preset = "quality" }
    "1440p-performance" = @{ Output = "2560x1440"; Preset = "performance" }
}
$selected = $modeMap[$Mode]

$switches = [ordered]@{
    VICTORY_GAME_DIR               = $GameDir
    VICTORY_CACHE_DIR              = $CacheDir
    VICTORY_DATA_DIR               = $DataDir
    VICTORY_FIDELITYFX_DIR         = $FidelityFxDir
    VICTORY_D3D12_ADAPTER          = $Adapter
    VICTORY_LOG                    = $LogLevel
    VICTORY_SKIP_MOVIES            = "1"
    VICTORY_AMBIENT                = "0.8"
    VICTORY_AMBIENT_AIR            = "1.5"
    VICTORY_RELAY                  = "2"
    VICTORY_WIDE_BACK              = "1"
    VICTORY_CARD_REHASH_RUNS       = "1"
    VICTORY_JOIN_COPIES            = "1"
    VICTORY_RELAY_COPY             = "1"
    VICTORY_CARD_STEPS             = "2"
    VICTORY_INDIRECT_BATCH         = "2"
    VICTORY_MAP_THREADS            = "1"
    VICTORY_CARD_AWAKE             = "1"
    VICTORY_SHOW_AFTER             = "1"
    VICTORY_THIN                   = "1"
    VICTORY_JOIN_PARTS             = "8"
    VICTORY_JOIN_PARTS_DRAWS       = "500"
    VICTORY_LEVELS_ON_DEMAND       = "1"
    VICTORY_CARD_BUFFERS_MIN_KB    = "64"
    VICTORY_TEXTURE_NO_WAIT        = "1"
    VICTORY_INDIRECT_WINDOW        = "1"
    VICTORY_LIVE_TEXTURES          = "0"
    VICTORY_NAN_GUARD              = "1"
    VICTORY_WC_NO_BACK             = "1"
    VICTORY_PIPELINE_BOOK          = "0"
    VICTORY_PORT_CONSTANTS         = "1"
    VICTORY_PORT_CONSTANTS_ORDER   = "0"
    VICTORY_PORT_DESCRIPTORS       = "1"
    VICTORY_PORT_CBV               = "1"
    VICTORY_PORT_GUARD             = "1"
    VICTORY_PORT_JOURNAL           = "1"
    VICTORY_PANEL                  = "1"
    VICTORY_FRAME_INTERVAL_MS      = "16.667"
    VICTORY_FRAME_INTERVAL_DRAWS   = "500"
    VICTORY_KBM_GTA                = "1"
    VICTORY_MOUSE_SENS             = "1.0"
    VICTORY_RESIDENCY              = "1"
    VICTORY_UPLOAD_AHEAD           = "1"
    VICTORY_VIEW_POOL              = "1"
    VICTORY_UPLOAD_POOL            = "1"
    VICTORY_LIST_TIGHT             = "85"
    VICTORY_TWIN_EXACT             = "1"
    VICTORY_OUTPUT                 = $selected.Output
    VICTORY_FSR_4K                 = $selected.Preset
    VICTORY_TEXTURE_PARTIAL_SOON   = "0"
    VICTORY_TEXTURE_DUE_TURNS      = "0"
    VICTORY_SPARE_COMMIT_MB        = "2048"
    VICTORY_WINDOW_KB              = "1024"
    VICTORY_WINDOW_TAILS           = "1"
    VICTORY_ALLOCATOR_TRIM         = "1"
    VICTORY_BUDGET_PACK            = "1"
    VICTORY_COMPARE_PIECES         = "1"
    VICTORY_SLOT_EVICT             = "1"
    VICTORY_SLOT_EVICT_PERCENT     = "45"
    VICTORY_SLOT_EVICT_LOW_PERCENT = "38"
    VICTORY_SLOT_EVICT_MB          = "256"
    VICTORY_BINDLESS_FEEDBACK      = "1"
    VICTORY_GPU_DETILE             = "1"
    VICTORY_GPU_DETILE_VERIFY      = "0"
    VICTORY_GPU_DETILE_RAW_MB      = "512"
    VICTORY_GPU_DETILE_OUT_MB      = "512"
    VICTORY_GPU_DETILE_TRIM        = "1"
    VICTORY_GPU_DETILE_SMALL_MB    = "64"
}
if ($NoWaitResident) { $switches["VICTORY_WAIT_RESIDENT"] = "0" }

Get-ChildItem Env:VICTORY_* | ForEach-Object { Remove-Item "Env:$($_.Name)" }
foreach ($k in $switches.Keys) { Set-Item "Env:$k" $switches[$k] }

if ($WarmOnly) {
    Write-Host "Pre-translating shaders (with VICTORY_BINDLESS_FEEDBACK=1, VICTORY_NAN_GUARD=1) into $CacheDir ..." -ForegroundColor Cyan
    & $VictoryExe shaders
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Write-Host "Pre-warming drawn DX12 pipelines ..." -ForegroundColor Cyan
    & $VictoryExe warm --used --again
    exit $LASTEXITCODE
}

Write-Host "Launching Series X ($($selected.Output), FSR4 $($selected.Preset), GPU Detile + Slot Evict + Bindless Feedback, RT off)..." -ForegroundColor Green
& $VictoryExe run $GameExe --console series-x --execute
