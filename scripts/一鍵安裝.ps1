# RuhI (如喜) 通用多語系智慧型輸入法 - 一鍵安裝與註冊腳本
# 符合 Windows 10 / 11 純 TSF 與 Win32 傳統相容性規範 (TSF_WIN32_COMPATIBILITY_AND_INSTALLER_SPEC)
# 強制 UTF-8 with BOM 編碼

# ── 1. 系統管理員權限自我提升檢驗 ──
$libAdmin = Join-Path $PSScriptRoot "_lib\ps\Ensure-Admin.ps1"
if (-not (Test-Path $libAdmin)) { $libAdmin = "C:\ATGprjs\_lib\ps\Ensure-Admin.ps1" }
if (Test-Path $libAdmin) {
    . $libAdmin
} else {
    $currentIdentity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $currentPrincipal = New-Object Security.Principal.WindowsPrincipal($currentIdentity)
    if (-not $currentPrincipal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        Write-Host "正在請求系統管理員授權以註冊 TSF 系統服務..." -ForegroundColor Cyan
        $argList = "-NoProfile -ExecutionPolicy Bypass -File `"" + $MyInvocation.MyCommand.Path + "`""
        Start-Process powershell.exe -ArgumentList $argList -Verb RunAs
        exit
    }
}

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

Write-Host "========================================================" -ForegroundColor Cyan
Write-Host "  正在安裝 RuhI (如喜) 通用多語系智慧型輸入法..." -ForegroundColor Cyan
Write-Host "========================================================" -ForegroundColor Cyan

# ── 2. 定位核心檔案 ──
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

if (-not $dllPath) {
    Write-Host "`n  【安裝失敗】找不到核心檔案 ruhi_tsf.dll！" -ForegroundColor Red
    Read-Host "請按 Enter 鍵結束"
    exit 1
}

$installDir = Split-Path -Parent $dllPath
Write-Host "  安裝與執行目錄: $installDir" -ForegroundColor DarkGray
Write-Host "  核心模組路徑:   $dllPath" -ForegroundColor DarkGray

# ── 3. 步驟 1：具象化設定檔並宣告全體使用者與 AppContainer 讀取權限 ──
foreach ($pair in @(
    @("config.json", "config.example.json"),
    @("settings_config.json", "settings_config.example.json")
)) {
    $livePath = Join-Path $installDir $pair[0]
    $exPath = Join-Path $installDir $pair[1]
    if ((-not (Test-Path $livePath)) -and (Test-Path $exPath)) {
        Copy-Item -Path $exPath -Destination $livePath -Force
    }
}

Write-Host "  [1/5] 配置安全性存取清單 (ACL: ALL_APPLICATION_PACKAGES 及 Users)..." -ForegroundColor Green
try {
    & icacls "$installDir" /grant "*S-1-15-2-1:(OI)(CI)RX" /T /Q 2>$null | Out-Null
    & icacls "$installDir" /grant "Users:(OI)(CI)RX" /T /Q 2>$null | Out-Null
    $dataDir = Join-Path $installDir "data"
    if (Test-Path $dataDir) { & icacls "$dataDir" /grant "Users:(OI)(CI)M" /T /Q 2>$null | Out-Null }
    foreach ($rwFile in @("config.json", "settings_config.json", "user_dict.tsv", "user_cache_lm.tsv", "user_sem_profile.rsem", "variant_prefs.json", "user_western_prefs.json")) {
        $rwPath = Join-Path $installDir $rwFile
        if (Test-Path $rwPath) { & icacls "$rwPath" /grant "Users:M" /Q 2>$null | Out-Null }
    }
} catch {}

# ── 4. 步驟 2：暫停文字服務框架與側車／設定介面（防檔案鎖定） ──
Write-Host "  [2/5] 暫停文字服務框架監聽 (ctfmon.exe / ruhi_reranker / ruhi-settings)..." -ForegroundColor Green
try {
    Get-Process -Name ctfmon, ruhi_reranker, ruhi-settings -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
} catch {}
Start-Sleep -Milliseconds 300

# ── 5. 步驟 3：清理搬移或舊版殘留之 COM/TIP 登錄並執行註冊 ──
$ruhiClsid = "{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}"
$inprocKey = "HKLM:\SOFTWARE\Classes\CLSID\$ruhiClsid\InprocServer32"
try {
    if (Test-Path $inprocKey) {
        $oldDll = (Get-ItemProperty -Path $inprocKey -ErrorAction SilentlyContinue).'(default)'
        if ($oldDll -and ($oldDll.Trim() -ine $dllPath)) {
            Write-Host "  [偵測到搬移／舊版註冊] 先卸載既有路徑: $oldDll" -ForegroundColor Yellow
            if (Test-Path $oldDll) {
                Start-Process -FilePath "regsvr32.exe" -ArgumentList "/u", "/s", ('"' + $oldDll + '"') -Wait | Out-Null
            }
            Remove-Item -Path "HKLM:\SOFTWARE\Classes\CLSID\$ruhiClsid" -Recurse -Force -ErrorAction SilentlyContinue
            Remove-Item -Path "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$ruhiClsid" -Recurse -Force -ErrorAction SilentlyContinue
            Remove-Item -Path "HKCU:\Software\Microsoft\CTF\TIP\$ruhiClsid" -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
} catch {}

Write-Host "  [3/5] 註冊 TSF COM 伺服器..." -ForegroundColor Green
$regsvr = Start-Process -FilePath "regsvr32.exe" -ArgumentList "/s", ('"' + $dllPath + '"') -Wait -PassThru
if ($regsvr.ExitCode -ne 0) {
    Write-Host "`n  【安裝警告】regsvr32 回傳代碼: $($regsvr.ExitCode)" -ForegroundColor Yellow
}
try {
    $verifiedDll = (Get-ItemProperty -Path $inprocKey -ErrorAction SilentlyContinue).'(default)'
    if (-not $verifiedDll -or ($verifiedDll.Trim() -ine $dllPath)) {
        Write-Host "  【警告】登錄檔 InprocServer32 與本次 DLL 路徑不一致（目前為: $verifiedDll）" -ForegroundColor Yellow
    }
} catch {}

# ── 6. 步驟 4：執行清理與 Win32 Assemblies 關聯 ──
Write-Host "  [4/5] 配置繁中 Assemblies 預設值並清理無效替代佈局..." -ForegroundColor Green
try {
    # 清理無效 SubstituteLayout
    $lpKey = "HKLM:\SOFTWARE\Microsoft\CTF\TIP\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}\LanguageProfile\0x00000404\{F52A781B-8321-48E6-A145-C89B0981E7D2}"
    if (Test-Path $lpKey) {
        Remove-ItemProperty -Path $lpKey -Name "SubstituteLayout" -ErrorAction SilentlyContinue
    }
} catch {}

try {
    # 配置 HKCU Assemblies 與 SortOrder (0x04040404 標準代碼)
    $asmKey = "HKCU:\Software\Microsoft\CTF\Assemblies\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}"
    if (-not (Test-Path $asmKey)) { New-Item -Path $asmKey -Force | Out-Null }
    Set-ItemProperty -Path $asmKey -Name "Default" -Value "{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}" -Type String
    Set-ItemProperty -Path $asmKey -Name "Profile" -Value "{F52A781B-8321-48E6-A145-C89B0981E7D2}" -Type String
    Set-ItemProperty -Path $asmKey -Name "KeyboardLayout" -Value 0x04040404 -Type DWord

    $sortKey = "HKCU:\Software\Microsoft\CTF\SortOrder\AssemblyItem\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}\00000000"
    if (-not (Test-Path $sortKey)) { New-Item -Path $sortKey -Force | Out-Null }
    Set-ItemProperty -Path $sortKey -Name "CLSID" -Value "{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}" -Type String
    Set-ItemProperty -Path $sortKey -Name "Profile" -Value "{F52A781B-8321-48E6-A145-C89B0981E7D2}" -Type String
    Set-ItemProperty -Path $sortKey -Name "KeyboardLayout" -Value 0x04040404 -Type DWord
} catch {
    Write-Host "  [提示] 設定 Assemblies 時發生例外：$($_.Exception.Message)" -ForegroundColor Yellow
}

# ── 7. 步驟 5：重啟文字服務框架 ──
Write-Host "  [5/5] 喚起文字服務框架 (ctfmon.exe)..." -ForegroundColor Green
Start-Process "ctfmon.exe"

Write-Host ""
Write-Host "========================================================" -ForegroundColor Cyan
Write-Host "  【安裝完成！】RuhI (如喜) 已成功安裝並啟用！" -ForegroundColor Green
Write-Host "  ★ 直接按 [Win + 空白鍵] 即可切換至如喜輸入法開始體驗！" -ForegroundColor Yellow
Write-Host "========================================================" -ForegroundColor Cyan
Write-Host ""

$settingsExe = Join-Path $installDir "ruhi-settings.exe"
if (Test-Path $settingsExe) {
    try {
        $null = & $settingsExe --check-glms 2>$null
        if ($LASTEXITCODE -eq 2) {
            $ans = Read-Host "偵測到尚未安裝 GLMs 雙專家語意模型包 (~271 MB) 或版本過舊，是否開啟設定中心下載？ [y/N]"
            if ($ans -match '^(y|yes)$') {
                Start-Process -FilePath $settingsExe -ArgumentList "--prompt-glms" -WorkingDirectory $installDir
            } else {
                Write-Host "  [提示] 已略過 GLMs 下載（離線規則與 N-gram 引擎正常可用；日後可於設定中心補載）。" -ForegroundColor DarkGray
            }
        } elseif ($LASTEXITCODE -eq 0) {
            Write-Host "  [OK] 本機雙專家 GLMs 模型已是相容最新狀態。" -ForegroundColor Green
        }
    } catch {}
}

if ((Test-Path "C:\ATGprjs\ruhi\config.json") -and (-not (Test-Path "C:\ATGprjs\ruhi\ruhi-core")) -and ($installDir -ine "C:\ATGprjs\ruhi")) {
    Write-Host "  [提示] 偵測到舊版設定遺留目錄 C:\ATGprjs\ruhi（已由新版單一設定路徑取代），確認無個人詞庫需保留後可安全刪除。" -ForegroundColor Yellow
    Write-Host ""
}

Read-Host "請按 Enter 鍵結束"
