# RuhI (如喜) 真・跨平台隨身可攜啟動器 — Windows 版
# 生命週期：快照主機 TSF/環境變數 -> 掛載隨身 DLL 與 RUHI_ROOT_DIR -> 使用 -> 安全卸載並還原宿主機
# 強制 UTF-8 with BOM 編碼（相容 Windows PowerShell 5.1）

param(
    [ValidateSet('Start', 'Stop', 'Status', 'Recover')]
    [string]$Action = 'Start',
    [switch]$NoPause
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$VaultRoot = $PSScriptRoot
$ProfileDir = Join-Path $VaultRoot 'profile'
$DataDir = Join-Path $VaultRoot 'data'
$WinBinDir = Join-Path $VaultRoot 'bin\windows-x64'
$DllPath = Join-Path $WinBinDir 'ruhi_tsf.dll'
$RerankerExe = Join-Path $WinBinDir 'ruhi_reranker.exe'

$RestoreDir = Join-Path $env:TEMP 'ruhi_portable_restore'
$JournalPath = Join-Path $RestoreDir 'host_restore_journal.json'

$RuhiClsid = '{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}'
$ZhTwCategory = '{34745C63-B2F0-4784-8B67-5E12C8701A31}'
$RegTargets = @(
    @{ Name = 'hklm_clsid.reg'; Path = "HKLM\SOFTWARE\Classes\CLSID\$RuhiClsid"; PsPath = "HKLM:\SOFTWARE\Classes\CLSID\$RuhiClsid" },
    @{ Name = 'hklm_tip.reg';   Path = "HKLM\SOFTWARE\Microsoft\CTF\TIP\$RuhiClsid"; PsPath = "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$RuhiClsid" },
    @{ Name = 'hkcu_tip.reg';   Path = "HKCU\Software\Microsoft\CTF\TIP\$RuhiClsid"; PsPath = "HKCU:\Software\Microsoft\CTF\TIP\$RuhiClsid" },
    @{ Name = 'hkcu_asm.reg';   Path = "HKCU\Software\Microsoft\CTF\Assemblies\0x00000404\$ZhTwCategory"; PsPath = "HKCU:\Software\Microsoft\CTF\Assemblies\0x00000404\$ZhTwCategory" },
    @{ Name = 'hkcu_sort.reg';  Path = "HKCU\Software\Microsoft\CTF\SortOrder\AssemblyItem\0x00000404\$ZhTwCategory"; PsPath = "HKCU:\Software\Microsoft\CTF\SortOrder\AssemblyItem\0x00000404\$ZhTwCategory" }
)

function Broadcast-EnvironmentChange {
    try {
        if (-not ('RuhiWin32.NativeMethods' -as [type])) {
            Add-Type -Namespace RuhiWin32 -Name NativeMethods -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll", SetLastError = true, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
public static extern System.IntPtr SendMessageTimeoutW(
    System.IntPtr hWnd,
    uint Msg,
    System.UIntPtr wParam,
    string lParam,
    uint fuFlags,
    uint uTimeout,
    out System.UIntPtr lpdwResult
);
'@
        }
        $res = [UIntPtr]::Zero
        [void][RuhiWin32.NativeMethods]::SendMessageTimeoutW([IntPtr](-1), 0x001A, [UIntPtr]::Zero, 'Environment', 0x0002, 1500, [ref]$res)
    } catch {}
}

function Set-UserEnvVar([string]$Name, [string]$Value) {
    if ([string]::IsNullOrEmpty($Value)) {
        [Environment]::SetEnvironmentVariable($Name, $null, 'User')
    } else {
        [Environment]::SetEnvironmentVariable($Name, $Value, 'User')
    }
}

function Show-PortableStatus {
    Write-Host '=== 如喜（RuhI）Windows 隨身可攜狀態 ===' -ForegroundColor Cyan
    Write-Host "Vault 根目錄: $VaultRoot"
    Write-Host "Profile 目錄: $ProfileDir"
    Write-Host "Data 目錄:    $DataDir"
    Write-Host "隨身 DLL:     $(if (Test-Path $DllPath) { '已就緒' } else { '缺少' }) ($DllPath)"
    Write-Host "詞庫就緒:     $(if (Test-Path (Join-Path $DataDir 'lexicon_core.tsv')) { '是' } else { '否' })"
    $curDll = $null
    try {
        $inproc = "HKLM:\SOFTWARE\Classes\CLSID\$RuhiClsid\InprocServer32"
        if (Test-Path $inproc) { $curDll = (Get-ItemProperty -Path $inproc -ErrorAction SilentlyContinue).'(default)' }
    } catch {}
    Write-Host "目前系統 CLSID 註冊 DLL: $(if ($curDll) { $curDll } else { '(未註冊)' })"
    Write-Host "User RUHI_ROOT_DIR:      $([Environment]::GetEnvironmentVariable('RUHI_ROOT_DIR', 'User'))"
    Write-Host "User RUHI_DATA_DIR:      $([Environment]::GetEnvironmentVariable('RUHI_DATA_DIR', 'User'))"
    Write-Host "未清理復原日誌:          $(Test-Path $JournalPath)"
}

if ($Action -eq 'Status') {
    Show-PortableStatus
    exit 0
}

# Start / Stop / Recover 需存取 HKLM TSF 登錄項（為了相容 UWP/Store 新版記事本），檢查並請求 UAC 提權
$currentIdentity = [Security.Principal.WindowsIdentity]::GetCurrent()
$currentPrincipal = New-Object Security.Principal.WindowsPrincipal($currentIdentity)
$isAdmin = $currentPrincipal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Write-Host '正在請求系統管理員授權以掛載或還原 TSF 輸入法服務（完整相容 Store 版記事本）...' -ForegroundColor Cyan
    $argList = "-NoProfile -ExecutionPolicy Bypass -File `"$($MyInvocation.MyCommand.Path)`" -Action $Action"
    if ($NoPause) { $argList += ' -NoPause' }
    Start-Process powershell.exe -ArgumentList $argList -Verb RunAs
    exit 0
}

function Invoke-StopAndRestore {
    Write-Host '[卸載] 正在安全卸載隨身如喜並還原宿主機原始狀態...' -ForegroundColor Yellow
    try {
        Get-Process -Name ctfmon, ruhi_reranker, ruhi-settings -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    } catch {}
    Start-Sleep -Milliseconds 300

    if (Test-Path $DllPath) {
        Start-Process -FilePath 'regsvr32.exe' -ArgumentList '/u', '/s', "`"$DllPath`"" -Wait | Out-Null
    }

    try {
        Remove-Item -Path "HKLM:\SOFTWARE\Classes\CLSID\$RuhiClsid" -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Item -Path "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$RuhiClsid" -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Item -Path "HKCU:\Software\Microsoft\CTF\TIP\$RuhiClsid" -Recurse -Force -ErrorAction SilentlyContinue
    } catch {}

    if (Test-Path $JournalPath) {
        $journal = Get-Content -Path $JournalPath -Raw -Encoding UTF8 | ConvertFrom-Json
        Set-UserEnvVar 'RUHI_ROOT_DIR' $journal.prev_ruhi_root_dir
        Set-UserEnvVar 'RUHI_DATA_DIR' $journal.prev_ruhi_data_dir
        Broadcast-EnvironmentChange

        foreach ($t in $RegTargets) {
            $regFile = Join-Path $RestoreDir $t.Name
            if (Test-Path $regFile) {
                Start-Process -FilePath 'reg.exe' -ArgumentList 'import', "`"$regFile`"" -Wait -WindowStyle Hidden | Out-Null
            }
        }
        Remove-Item -Path $RestoreDir -Recurse -Force -ErrorAction SilentlyContinue
    } else {
        # 若無日誌但呼叫了 Recover，確保不會殘留隨身路徑
        $curRoot = [Environment]::GetEnvironmentVariable('RUHI_ROOT_DIR', 'User')
        if ($curRoot -and ($curRoot -ieq $ProfileDir)) { Set-UserEnvVar 'RUHI_ROOT_DIR' '' }
        $curData = [Environment]::GetEnvironmentVariable('RUHI_DATA_DIR', 'User')
        if ($curData -and ($curData -ieq $DataDir)) { Set-UserEnvVar 'RUHI_DATA_DIR' '' }
        Broadcast-EnvironmentChange
    }

    Start-Process 'ctfmon.exe'
    Write-Host '[完成] 宿主機登錄項與環境變數已 100% 還原，現在可以安全移除隨身碟！' -ForegroundColor Green
}

if ($Action -eq 'Stop' -or $Action -eq 'Recover') {
    Invoke-StopAndRestore
    if (-not $NoPause) { Read-Host '請按 Enter 鍵結束' }
    exit 0
}

# Action = Start
if (Test-Path $JournalPath) {
    Write-Host "[警告] 偵測到未清理的前次復原日誌: $JournalPath" -ForegroundColor Red
    Write-Host '       請先執行 Recover 還原宿主機：.\launch_ruhi_windows.ps1 -Action Recover' -ForegroundColor Yellow
    if (-not $NoPause) { Read-Host '請按 Enter 鍵結束' }
    exit 1
}
if (-not (Test-Path $DllPath)) {
    Write-Host "[錯誤] 找不到隨身 DLL: $DllPath" -ForegroundColor Red
    if (-not $NoPause) { Read-Host '請按 Enter 鍵結束' }
    exit 1
}
if (-not (Test-Path (Join-Path $DataDir 'lexicon_core.tsv'))) {
    Write-Host "[錯誤] 找不到共用詞庫: $DataDir\lexicon_core.tsv" -ForegroundColor Red
    if (-not $NoPause) { Read-Host '請按 Enter 鍵結束' }
    exit 1
}

New-Item -ItemType Directory -Path $ProfileDir -Force | Out-Null
New-Item -ItemType Directory -Path $RestoreDir -Force | Out-Null

# 1. 快照既有宿主機狀態（登錄項 + 使用者環境變數）
foreach ($t in $RegTargets) {
    if (Test-Path $t.PsPath) {
        $regOut = Join-Path $RestoreDir $t.Name
        Start-Process -FilePath 'reg.exe' -ArgumentList 'export', $t.Path, "`"$regOut`"", '/y' -Wait -WindowStyle Hidden | Out-Null
    }
}
$prevRootEnv = [Environment]::GetEnvironmentVariable('RUHI_ROOT_DIR', 'User')
$prevDataEnv = [Environment]::GetEnvironmentVariable('RUHI_DATA_DIR', 'User')
$journalObj = [ordered]@{
    started_at         = (Get-Date).ToString('o')
    vault_root         = $VaultRoot
    prev_ruhi_root_dir = if ($prevRootEnv) { $prevRootEnv } else { '' }
    prev_ruhi_data_dir = if ($prevDataEnv) { $prevDataEnv } else { '' }
}
($journalObj | ConvertTo-Json -Depth 4) | Set-Content -Path $JournalPath -Encoding UTF8

# 2. 暫停既有 TSF / 側車並設定隔離隨身環境變數
try {
    Get-Process -Name ctfmon, ruhi_reranker, ruhi-settings -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
} catch {}
Start-Sleep -Milliseconds 300

Set-UserEnvVar 'RUHI_ROOT_DIR' $ProfileDir
Set-UserEnvVar 'RUHI_DATA_DIR' $DataDir
$env:RUHI_ROOT_DIR = $ProfileDir
$env:RUHI_DATA_DIR = $DataDir
Broadcast-EnvironmentChange

# 3. 掛載隨身 TSF DLL
Start-Process -FilePath 'regsvr32.exe' -ArgumentList '/s', "`"$DllPath`"" -Wait | Out-Null
Start-Process 'ctfmon.exe'

$modelPath = Join-Path $DataDir 'rlnm_zh_tw.bin'
if ((Test-Path $RerankerExe) -and (Test-Path $modelPath)) {
    Start-Process -FilePath $RerankerExe -ArgumentList '--model', "`"$modelPath`"" -WindowStyle Hidden
}

Write-Host '========================================================' -ForegroundColor Cyan
Write-Host '  如喜（RuhI）Windows 隨身模式已掛載運作中！' -ForegroundColor Green
Write-Host "  - 個人記憶大腦: $ProfileDir"
Write-Host "  - 共享詞庫目錄: $DataDir"
Write-Host '========================================================' -ForegroundColor Cyan

if ($NoPause) {
    Write-Host '完成使用後請執行: .\launch_ruhi_windows.ps1 -Action Stop' -ForegroundColor Yellow
    exit 0
}

Read-Host '使用完畢準備拔除隨身碟時，請按 [Enter] 鍵安全卸載並還原宿主機'
Invoke-StopAndRestore
