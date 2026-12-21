; RuhI (如喜) 通用多語系智慧型輸入法 - 官方 Inno Setup 標準安裝腳本
; 符合 Windows 10 / 11 64 位元純 TSF 與 Win32 全生態相容性規範 (TSF_WIN32_COMPATIBILITY_AND_INSTALLER_SPEC)

#define MyAppName "RuhI 如喜通用智慧型輸入法"
#ifndef MyAppVersion
#define MyAppVersion "0.9.261221.1"
#endif
#define MyAppPublisher "RuhOS Community"
#define MyAppURL "https://github.com/Yuktesha/ruhi"
#define MyAppExeName "ruhi-settings.exe"

[Setup]
AppId={{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
VersionInfoVersion=0.9.26.1221
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
DefaultDirName={autopf}\RuhI
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
OutputDir=..\dist
OutputBaseFilename=RuhI_Setup_v{#MyAppVersion}
SetupIconFile=..\assets\ruhi.ico
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
CloseApplications=force

[Languages]
Name: "chinesetraditional"; MessagesFile: "ChineseTraditional.isl"

[Tasks]
Name: "telemetry_consent"; Description: "同意在手動改字時記錄匿名對照句，並經啟發式個資過濾後依設定週期回傳至官方雲端語料表以協助優化語意（預設不勾選，隨時可於設定中心更改）"; Flags: unchecked
Name: "enable_neural_reranker"; Description: "啟用選配離線雙專家神經語言重排（Deep-XL 105M 雙向 + BiSem-70M，支援 DX12/Vulkan GPU 自動加速與 CPU SIMD 回退，預設不勾選，可隨時於設定中心切換）"; Flags: unchecked

#define StageDir "..\dist\RuhI_v" + MyAppVersion + "_Windows_x64"

[Files]
; 核心二進位檔與圖示 (100% Pure Rust: ruhi_tsf.dll, ruhi.dll, ruhi-settings.exe)
Source: "{#StageDir}\ruhi_tsf.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#StageDir}\ruhi.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#StageDir}\ruhi-settings.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\ruhi_reranker.exe"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#StageDir}\ruhi.ico"; DestDir: "{app}"; Flags: ignoreversion

; 完整詞庫與轉移引力資料
Source: "{#StageDir}\data\*"; DestDir: "{app}\data"; Flags: ignoreversion recursesubdirs createallsubdirs

; 偏好設定中心設定檔與使用者詞庫（自不含個人資料與 Webhook 網址之範本建立；升級時完整保留使用者既有設定與自建詞庫）
Source: "{#StageDir}\settings_config.example.json"; DestDir: "{app}"; DestName: "settings_config.json"; Flags: ignoreversion onlyifdoesntexist
Source: "{#StageDir}\config.example.json"; DestDir: "{app}"; DestName: "config.json"; Flags: ignoreversion onlyifdoesntexist
Source: "{#StageDir}\settings_config.example.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\config.example.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\user_dict.tsv"; DestDir: "{app}"; Flags: ignoreversion onlyifdoesntexist
Source: "{#StageDir}\user_cache_lm.tsv"; DestDir: "{app}"; Flags: ignoreversion onlyifdoesntexist
Source: "{#StageDir}\variant_prefs.json"; DestDir: "{app}"; Flags: ignoreversion onlyifdoesntexist
Source: "{#StageDir}\user_western_prefs.json"; DestDir: "{app}"; Flags: ignoreversion onlyifdoesntexist

; 管理與日常熱重載工具
Source: "{#StageDir}\run_settings.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\hot_reload.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\run_reranker.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\一鍵安裝.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\一鍵解除安裝.ps1"; DestDir: "{app}"; Flags: ignoreversion

; 專案宣告與使用者文件
Source: "{#StageDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme
Source: "{#StageDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\THIRD_PARTY_LICENSES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\docs\RUHI_LINGUISTIC_ARCHITECTURE_AND_AI_TUNING_SPEC.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\RUHI_LONGKAN_TECHNICAL_DISCLOSURE.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\RUHI_MULTILINGUAL_EXPANSION_GUIDE.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\RUHI_MULTILINGUAL_EXPANSION_GUIDE_EN.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\RUHI_WESTERN_INPUT_AND_MIXED_TYPING_BLUEPRINT.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\RUHI_KOREAN_RR_HANDOVER.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\RUHI_FOUR_CORNER_NUMPAD_SPEC.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\ruhi_interactive_workbench.html"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\TSF_WIN32_COMPATIBILITY_AND_INSTALLER_SPEC.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\RUHI_V1_NEURAL_RERANKER_SPEC.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\RUHI_V1_BENCHMARK_REPORT.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#StageDir}\docs\USER_MANUAL.md"; DestDir: "{app}\docs"; Flags: ignoreversion

[Icons]
Name: "{group}\如喜輸入法偏好設定"; Filename: "{app}\ruhi-settings.exe"; WorkingDir: "{app}"
Name: "{group}\如喜跨輸入法互動查碼與教學工作台"; Filename: "{app}\docs\ruhi_interactive_workbench.html"; WorkingDir: "{app}\docs"
Name: "{group}\如喜輸入法熱更新工具"; Filename: "powershell.exe"; Parameters: "-ExecutionPolicy Bypass -File ""{app}\hot_reload.ps1"""; WorkingDir: "{app}"
Name: "{group}\解除安裝如喜輸入法"; Filename: "{uninstallexe}"

[Code]
// 執行外部指令輔助函式
procedure ExecCmd(const Cmd: string; const Params: string);
var
  ResultCode: Integer;
begin
  Exec(Cmd, Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

// 暫停文字服務框架
procedure StopCtfmon();
begin
  ExecCmd('taskkill.exe', '/f /im ctfmon.exe');
  ExecCmd('taskkill.exe', '/f /im ruhi_reranker.exe');
  ExecCmd('taskkill.exe', '/f /im ruhi-settings.exe');
  Sleep(300);
end;

// 喚起文字服務框架
procedure StartCtfmon();
var
  ResultCode: Integer;
begin
  Exec('ctfmon.exe', '', '', SW_SHOWNORMAL, ewNoWait, ResultCode);
end;

// 安裝前準備
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopCtfmon();
  Result := '';
end;

// 安裝後步驟：落實 TSF_WIN32_COMPATIBILITY_AND_INSTALLER_SPEC 核心配置
procedure CurStepChanged(CurStep: TSetupStep);
var
  DllPath: string;
  OldDllPath: string;
  AppDir: string;
  TelemetryVal: string;
  NeuralVal: string;
  GlmCheckCode: Integer;
  GlmLaunchCode: Integer;
begin
  if CurStep = ssPostInstall then
  begin
    AppDir := ExpandConstant('{app}');
    DllPath := ExpandConstant('{app}\ruhi_tsf.dll');

    // 1. 配置最小權限安全性存取清單 (ACL)：
    //    - 程式主目錄與二進位檔 (.dll / .exe) 僅授予 ALL_APPLICATION_PACKAGES 與 Users 讀取與執行權限 (RX)，嚴防非管理員覆寫執行檔造成權限提升 (LPE)
    //    - 僅對 data\ 資料夾、設定檔 (config.json / settings_config.json / variant_prefs.json)、使用者詞庫 (user_dict.tsv)、語意分析檔 (user_sem_profile.rsem) 與情境快取模型 (user_cache_lm.tsv) 授予 Users 修改權限 (M)
    ExecCmd('icacls.exe', '"' + AppDir + '" /grant *S-1-15-2-1:(OI)(CI)RX /T /Q');
    ExecCmd('icacls.exe', '"' + AppDir + '" /grant Users:(OI)(CI)RX /T /Q');
    ExecCmd('icacls.exe', '"' + AppDir + '\data" /grant Users:(OI)(CI)M /T /Q');
    ExecCmd('icacls.exe', '"' + AppDir + '\config.json" /grant Users:M /Q');
    ExecCmd('icacls.exe', '"' + AppDir + '\settings_config.json" /grant Users:M /Q');
    ExecCmd('icacls.exe', '"' + AppDir + '\user_dict.tsv" /grant Users:M /Q');
    ExecCmd('icacls.exe', '"' + AppDir + '\user_cache_lm.tsv" /grant Users:M /Q');
    ExecCmd('icacls.exe', '"' + AppDir + '\user_sem_profile.rsem" /grant Users:M /Q');
    ExecCmd('icacls.exe', '"' + AppDir + '\variant_prefs.json" /grant Users:M /Q');
    ExecCmd('icacls.exe', '"' + AppDir + '\user_western_prefs.json" /grant Users:M /Q');

    // 2. 若曾安裝於 Portable 等其他路徑，先反註冊並清理舊 CLSID / TIP 殘留再註冊新版
    if RegQueryStringValue(HKEY_LOCAL_MACHINE,
      'SOFTWARE\Classes\CLSID\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}\InprocServer32',
      '', OldDllPath) then
    begin
      if (OldDllPath <> '') and (CompareText(OldDllPath, DllPath) <> 0) then
      begin
        if FileExists(OldDllPath) then
          ExecCmd('regsvr32.exe', '/u /s "' + OldDllPath + '"');
        RegDeleteKeyIncludingSubkeys(HKEY_LOCAL_MACHINE,
          'SOFTWARE\Classes\CLSID\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}');
        RegDeleteKeyIncludingSubkeys(HKEY_LOCAL_MACHINE,
          'SOFTWARE\Microsoft\CTF\TIP\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}');
        RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER,
          'Software\Microsoft\CTF\TIP\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}');
      end;
    end;

    // 註冊 TSF COM 伺服器
    ExecCmd('regsvr32.exe', '/s "' + DllPath + '"');

    // 3. 清理無效 SubstituteLayout (純 TSF TIP 絕不包含無效實體鍵盤代碼)
    RegDeleteValue(HKEY_LOCAL_MACHINE,
      'SOFTWARE\Microsoft\CTF\TIP\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}\LanguageProfile\0x00000404\{F52A781B-8321-48E6-A145-C89B0981E7D2}',
      'SubstituteLayout');

    // 4. 配置 HKCU Assemblies 與 SortOrder 為 0x04040404 (確保傳統 Win32 軟體如 LibreOffice / 命令提示字元即裝即用)
    RegWriteStringValue(HKEY_CURRENT_USER,
      'Software\Microsoft\CTF\Assemblies\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}',
      'Default', '{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}');
    RegWriteStringValue(HKEY_CURRENT_USER,
      'Software\Microsoft\CTF\Assemblies\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}',
      'Profile', '{F52A781B-8321-48E6-A145-C89B0981E7D2}');
    RegWriteDWordValue(HKEY_CURRENT_USER,
      'Software\Microsoft\CTF\Assemblies\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}',
      'KeyboardLayout', $04040404);

    RegWriteStringValue(HKEY_CURRENT_USER,
      'Software\Microsoft\CTF\SortOrder\AssemblyItem\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}\00000000',
      'CLSID', '{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}');
    RegWriteStringValue(HKEY_CURRENT_USER,
      'Software\Microsoft\CTF\SortOrder\AssemblyItem\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}\00000000',
      'Profile', '{F52A781B-8321-48E6-A145-C89B0981E7D2}');
    RegWriteDWordValue(HKEY_CURRENT_USER,
      'Software\Microsoft\CTF\SortOrder\AssemblyItem\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}\00000000',
      'KeyboardLayout', $04040404);

    // 5. 依據使用者安裝時勾選之同意狀態寫入無 BOM UTF-8 之 config.json 與 settings_config.json (telemetry_consent)
    if WizardIsTaskSelected('telemetry_consent') then
      TelemetryVal := '$true'
    else
      TelemetryVal := '$false';
    ExecCmd('powershell.exe', '-NoProfile -ExecutionPolicy Bypass -Command "' +
      '$enc = New-Object System.Text.UTF8Encoding($false); ' +
      '$p = ''' + AppDir + '\config.json''; ' +
      'if (Test-Path $p) { $j = Get-Content $p -Raw -Encoding UTF8 | ConvertFrom-Json; $j | Add-Member -NotePropertyName telemetry_consent -NotePropertyValue ' + TelemetryVal + ' -Force; [System.IO.File]::WriteAllText($p, ($j | ConvertTo-Json -Depth 5), $enc) }; ' +
      '$sp = ''' + AppDir + '\settings_config.json''; ' +
      'if (Test-Path $sp) { $sj = Get-Content $sp -Raw -Encoding UTF8 | ConvertFrom-Json; if (-not $sj.PSObject.Properties[''ai_and_privacy''] -or $null -eq $sj.ai_and_privacy) { $sj | Add-Member -NotePropertyName ai_and_privacy -NotePropertyValue ([PSCustomObject]@{}) -Force }; $sj.ai_and_privacy | Add-Member -NotePropertyName telemetry_consent -NotePropertyValue ' + TelemetryVal + ' -Force; [System.IO.File]::WriteAllText($sp, ($sj | ConvertTo-Json -Depth 5), $enc) }"');

    // 5b. 依據使用者安裝時勾選之選配輕量神經重排寫入無 BOM UTF-8 之 config.json 與 settings_config.json (enable_neural_reranker / lambda / timeout_ms)
    if WizardIsTaskSelected('enable_neural_reranker') then
      NeuralVal := '$true'
    else
      NeuralVal := '$false';
    ExecCmd('powershell.exe', '-NoProfile -ExecutionPolicy Bypass -Command "' +
      '$enc = New-Object System.Text.UTF8Encoding($false); ' +
      '$p = ''' + AppDir + '\config.json''; ' +
      'if (Test-Path $p) { $j = Get-Content $p -Raw -Encoding UTF8 | ConvertFrom-Json; $j | Add-Member -NotePropertyName enable_neural_reranker -NotePropertyValue ' + NeuralVal + ' -Force; if (-not $j.PSObject.Properties[''neural_reranker_lambda'']) { $j | Add-Member -NotePropertyName neural_reranker_lambda -NotePropertyValue 4.5 -Force }; if (-not $j.PSObject.Properties[''neural_reranker_timeout_ms'']) { $j | Add-Member -NotePropertyName neural_reranker_timeout_ms -NotePropertyValue 35 -Force }; [System.IO.File]::WriteAllText($p, ($j | ConvertTo-Json -Depth 5), $enc) }; ' +
      '$sp = ''' + AppDir + '\settings_config.json''; ' +
      'if (Test-Path $sp) { $sj = Get-Content $sp -Raw -Encoding UTF8 | ConvertFrom-Json; if (-not $sj.PSObject.Properties[''grammar''] -or $null -eq $sj.grammar) { $sj | Add-Member -NotePropertyName grammar -NotePropertyValue ([PSCustomObject]@{}) -Force }; $sj.grammar | Add-Member -NotePropertyName enable_neural_reranker -NotePropertyValue ' + NeuralVal + ' -Force; if (-not $sj.grammar.PSObject.Properties[''neural_reranker_lambda'']) { $sj.grammar | Add-Member -NotePropertyName neural_reranker_lambda -NotePropertyValue 4.5 -Force }; if (-not $sj.grammar.PSObject.Properties[''neural_reranker_timeout_ms'']) { $sj.grammar | Add-Member -NotePropertyName neural_reranker_timeout_ms -NotePropertyValue 35 -Force }; [System.IO.File]::WriteAllText($sp, ($sj | ConvertTo-Json -Depth 5), $enc) }"');

    // 5c. 檢查 GLMs 獨立模型包狀態（僅於全新缺少或版本過舊，exit code = 2 時才詢問使用者是否開啟設定中心下載）
    if (not WizardSilent) and FileExists(AppDir + '\ruhi-settings.exe') then
    begin
      if Exec(AppDir + '\ruhi-settings.exe', '--check-glms', AppDir, SW_HIDE, ewWaitUntilTerminated, GlmCheckCode) then
      begin
        if GlmCheckCode = 2 then
        begin
          if MsgBox('偵測到本機尚未安裝如喜雙專家 GLMs 語意模型包（約 271 MB），或本機模型版本過舊。' + #13#10 + #13#10 +
            '是否同意開啟「如喜偏好設定中心」下載並驗證最新 GLMs 模型？（選「否」仍可完整使用離線規則與 N-gram 引擎，日後隨時可於設定中心補載。）',
            mbConfirmation, MB_YESNO) = IDYES then
          begin
            Exec(AppDir + '\ruhi-settings.exe', '--prompt-glms', AppDir, SW_SHOWNORMAL, ewNoWait, GlmLaunchCode);
          end;
        end;
      end;
    end;

    // 6. 重新喚起文字服務框架
    StartCtfmon();
  end;
end;

// 解除安裝流程
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DllPath: string;
begin
  if CurUninstallStep = usUninstall then
  begin
    StopCtfmon();
    DllPath := ExpandConstant('{app}\ruhi_tsf.dll');

    // 反註冊 COM 伺服器並清理殘留 CLSID / TIP 鍵值
    ExecCmd('regsvr32.exe', '/u /s "' + DllPath + '"');
    RegDeleteKeyIncludingSubkeys(HKEY_LOCAL_MACHINE,
      'SOFTWARE\Classes\CLSID\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}');
    RegDeleteKeyIncludingSubkeys(HKEY_LOCAL_MACHINE,
      'SOFTWARE\Microsoft\CTF\TIP\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}');
    RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER,
      'Software\Microsoft\CTF\TIP\{E0B7F8C1-1823-42D8-99B1-5E8A719D3F10}');

    // 清理 Assemblies 與 SortOrder 鍵值
    RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER,
      'Software\Microsoft\CTF\Assemblies\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}');
    RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER,
      'Software\Microsoft\CTF\SortOrder\AssemblyItem\0x00000404\{34745C63-B2F0-4784-8B67-5E12C8701A31}');

    StartCtfmon();
  end;
end;
