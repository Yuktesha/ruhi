# RuhI (如喜) 通用多語系智慧型輸入法 - 一鍵解除安裝腳本
# 符合 Windows 10 / 11 純 TSF 規範 (TSF_WIN32_COMPATIBILITY_AND_INSTALLER_SPEC)
# 強制 UTF-8 with BOM 編碼

param(
    [switch]$PurgeUserData,
    [switch]$NoPause
)

# ── 1. 系統管理員權限自我提升檢驗 ──
$libAdmin = Join-Path $PSScriptRoot "_lib\ps\Ensure-Admin.ps1"
if (-not (Test-Path $libAdmin)) { $libAdmin = "C:\ATGprjs\_lib\ps\Ensure-Admin.ps1" }
$currentIdentity = [Security.Principal.WindowsIdentity]::GetCurrent()
$currentPrincipal = New-Object Security.Principal.WindowsPrincipal($currentIdentity)
$isAdmin = $currentPrincipal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ((-not $isAdmin) -and (Test-Path $libAdmin) -and (-not $PurgeUserData) -and (-not $NoPause)) {
    . $libAdmin
} elseif (-not $isAdmin) {
    Write-Host "正在請求系統管理員授權以註銷 TSF 系統服務..." -ForegroundColor Cyan
    $argList = "-NoProfile -ExecutionPolicy Bypass -File `"" + $MyInvocation.MyCommand.Path + "`""
    if ($PurgeUserData) { $argList += " -PurgeUserData" }
    if ($NoPause) { $argList += " -NoPause" }
    Start-Process powershell.exe -ArgumentList $argList -Verb RunAs
    exit
}

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

Write-Host "========================================================" -ForegroundColor Cyan
Write-Host "  正在解除安裝 RuhI (如喜) 通用多語系智慧型輸入法..." -ForegroundColor Cyan
Write-Host "========================================================" -ForegroundColor Cyan

# ── 2. 定位 DLL ──
$dllCandidates = @(
    (Join-Path $PSScriptRoot "ruhi_tsf.dll"),
    (Join-Path $PSScriptRoot "dist\ruhi_tsf.dll"),
    (Join-Path $PSScriptRoot "..\dist\ruhi_tsf.dll")
)
$dllPath = $null
foreach ($c in $dllCandidates) {
    if (Test-Path $c) {
        $dllPath = (Resolve-Path $c).Path
        break
    }
}

# 暫停 ctfmon、神經語言模型重排側車與偏好設定進程（避免解除安裝時鎖檔）
try {
    Get-Process -Name ctfmon, ruhi_reranker, ruhi-settings -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
} catch {}
Start-Sleep -Milliseconds 300

$ruhiClsid = "{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}"
$inprocKey = "HKLM:\SOFTWARE\Classes\CLSID\$ruhiClsid\InprocServer32"
$registeredDll = $null
try {
    if (Test-Path $inprocKey) {
        $registeredDll = (Get-ItemProperty -Path $inprocKey -ErrorAction SilentlyContinue).'(default)'
    }
} catch {}

# 執行 COM 註銷（同時覆蓋腳本旁 DLL 與登錄檔內殘留之搬移前舊路徑）
if ($dllPath -and (Test-Path $dllPath)) {
    Write-Host "  正在註銷目前路徑 TSF 元件: $dllPath" -ForegroundColor Yellow
    Start-Process -FilePath "regsvr32.exe" -ArgumentList "/u", "/s", ('"' + $dllPath + '"') -Wait | Out-Null
}
if ($registeredDll -and ($registeredDll.Trim() -ne "") -and ($registeredDll.Trim() -ine $dllPath) -and (Test-Path $registeredDll)) {
    Write-Host "  正在註銷登錄檔既有 TSF 元件: $registeredDll" -ForegroundColor Yellow
    Start-Process -FilePath "regsvr32.exe" -ArgumentList "/u", "/s", ('"' + $registeredDll + '"') -Wait | Out-Null
}

# 徹底清理殘留 CLSID / TIP / Assemblies 與屬於如喜的 SortOrder 項目
try {
    Remove-Item -Path "HKLM:\SOFTWARE\Classes\CLSID\$ruhiClsid" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$ruhiClsid" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path "HKCU:\Software\Microsoft\CTF\TIP\$ruhiClsid" -Recurse -Force -ErrorAction SilentlyContinue

    $asmKey = "HKCU:\Software\Microsoft\CTF\Assemblies\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}"
    if (Test-Path $asmKey) {
        $curDefault = (Get-ItemProperty -Path $asmKey -Name "Default" -ErrorAction SilentlyContinue).Default
        if ($curDefault -eq $ruhiClsid) {
            Remove-Item -Path $asmKey -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
    $sortKey = "HKCU:\Software\Microsoft\CTF\SortOrder\AssemblyItem\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}"
    if (Test-Path $sortKey) {
        Get-ChildItem -Path $sortKey -ErrorAction SilentlyContinue | ForEach-Object {
            $itemClsid = (Get-ItemProperty -Path $_.PSPath -Name "CLSID" -ErrorAction SilentlyContinue).CLSID
            if ($itemClsid -eq $ruhiClsid) {
                Remove-Item -Path $_.PSPath -Recurse -Force -ErrorAction SilentlyContinue
            }
        }
    }
} catch {}

# 偵測並選配清理使用者設定／快取／舊版遺留目錄
$residualDirs = New-Object System.Collections.Generic.List[string]
foreach ($candDir in @(
    (Join-Path $env:APPDATA "Ruhi"),
    (Join-Path $env:LOCALAPPDATA "Ruhi")
)) {
    if ($candDir -and (Test-Path $candDir)) { $residualDirs.Add($candDir) }
}
if ((Test-Path "C:\ATGprjs\ruhi") -and (-not (Test-Path "C:\ATGprjs\ruhi\ruhi-core"))) {
    $residualDirs.Add("C:\ATGprjs\ruhi")
}

if ($residualDirs.Count -gt 0) {
    $doPurge = $false
    if ($PurgeUserData) {
        $doPurge = $true
    } elseif (-not $NoPause) {
        Write-Host ""
        Write-Host "  偵測到以下設定／快取或舊版遺留資料夾：" -ForegroundColor Yellow
        foreach ($d in $residualDirs) { Write-Host "    - $d" -ForegroundColor DarkGray }
        $ans = Read-Host "  是否一併清理上述個人設定與日誌資料夾？(輸入 Y 刪除，直接按 Enter 保留) [y/N]"
        if ($ans -match '^[Yy]') { $doPurge = $true }
    }
    if ($doPurge) {
        foreach ($d in $residualDirs) {
            try {
                Remove-Item -Path $d -Recurse -Force -ErrorAction SilentlyContinue
                Write-Host "  已清理遺留資料夾: $d" -ForegroundColor Green
            } catch {}
        }
    }
}

# 重啟 ctfmon
Start-Process "ctfmon.exe"

Write-Host ""
Write-Host "  【已成功解除安裝】如喜輸入法及登錄殘留已自系統中安全移除。" -ForegroundColor Green
Write-Host "========================================================" -ForegroundColor Cyan
Write-Host ""
if (-not $NoPause) {
    Read-Host "請按 Enter 鍵結束"
}
