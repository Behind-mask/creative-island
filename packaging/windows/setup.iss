; The setup for Windows, made with Inno Setup 6.3 or newer (https://jrsoftware.org/isinfo.php):
;   python packaging\terms.py target\terms.rtf
;   python packaging\licences.py x86_64-pc-windows-msvc THIRD-PARTY-LICENCES.txt
;   iscc /DVersion=0.2.2 packaging\windows\setup.iss
; It installs for one person, so it asks for no administrator, and the app can still update itself there.

#ifndef Version
  #error Say which version it is: /DVersion=1.2.3
#endif
#define Web "https://github.com/Behind-mask/creative-island"
#define Root "..\.."

[Setup]
; (never change this: it is how Windows and newer setups know the program; src/update.rs has it, too)
AppId={{7C1F0B52-6A0E-4D0B-9C57-2E3B8B1D4A90}
AppName=creative-island
AppVersion={#Version}
AppVerName=creative-island {#Version}
AppPublisher=Behind-mask
AppPublisherURL={#Web}
AppSupportURL={#Web}/issues
AppUpdatesURL={#Web}/releases
VersionInfoVersion={#Version}
DefaultDirName={autopf}\creative-island
PrivilegesRequired=lowest
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupMutex=creative-island-setup
LicenseFile={#Root}\target\terms.rtf
WizardStyle=modern
WizardImageFile={#Root}\packaging\icons\setup-tall.bmp
WizardSmallImageFile={#Root}\packaging\icons\setup-small.bmp
SetupIconFile={#Root}\packaging\icons\creative-island.ico
UninstallDisplayIcon={app}\creative-island.exe
UninstallDisplayName=creative-island
DisableWelcomePage=no
DisableProgramGroupPage=yes
UsePreviousTasks=no
CloseApplications=yes
RestartApplications=no
Compression=lzma2
SolidCompression=yes
OutputDir={#Root}\dist
OutputBaseFilename=creative-island-{#Version}-windows-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "pt"; MessagesFile: "compiler:Languages\Portuguese.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
#ifexist AddBackslash(CompilerPath) + "Languages\Arabic.isl"
  #define Arabic
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"
#endif

[CustomMessages]
en.Login=Start at login
es.Login=Abrir al iniciar sesión
pt.Login=Abrir ao iniciar sessão
ru.Login=Запускать при входе в систему
en.DeleteData=Do you also want to delete your settings and everything you saved in creative-island, such as notes and tasks?%n%nThis can't be undone. Choose No to keep them for later.
es.DeleteData=¿Quieres eliminar también tus ajustes y todo lo que guardaste en creative-island, como notas y tareas?%n%nNo se puede deshacer. Elige No para conservarlos.
pt.DeleteData=Quer também eliminar as suas definições e tudo o que guardou no creative-island, como notas e tarefas?%n%nNão é possível anular. Escolha Não para os manter.
ru.DeleteData=Удалить также настройки и всё, что вы сохранили в creative-island, например заметки и задачи?%n%nЭто нельзя отменить. Выберите «Нет», чтобы сохранить их.
#ifdef Arabic
ar.Login=البدء عند تسجيل الدخول
ar.DeleteData=هل تريد أيضًا حذف إعداداتك وكل ما حفظته في creative-island، مثل الملاحظات والمهام؟%n%nلا يمكن التراجع عن ذلك. اختر «لا» للاحتفاظ بها.
#endif

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "login"; Description: "{cm:Login}"; Flags: unchecked

[Files]
Source: "{#Root}\target\release\creative-island.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Root}\THIRD-PARTY-LICENCES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\creative-island"; Filename: "{app}\creative-island.exe"
Name: "{autodesktop}\creative-island"; Filename: "{app}\creative-island.exe"; Tasks: desktopicon

[Registry]
; (the same value as the app's own switch, "Start at login")
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "creative-island"; ValueData: """{app}\creative-island.exe"""; Tasks: login

[Run]
Filename: "{app}\creative-island.exe"; Description: "{cm:LaunchProgram,creative-island}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; (what an update of the app itself may have left)
Type: files; Name: "{app}\creative-island.exe.old"
Type: files; Name: "{app}\creative-island.exe.new"
Type: files; Name: "{app}\creative-island.exe.bad"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

function InUse(const Name: String): Boolean;
var
  F: TFileStream;
begin
  Result := False;
  if FileExists(Name) then
    try
      F := TFileStream.Create(Name, fmOpenReadWrite or fmShareDenyNone);
      F.Free;
    except
      Result := True;
    end;
end;

{ Ask the running app to quit, and wait until its file is free. }
procedure Quit(const Program_: String);
var
  Code, I: Integer;
begin
  Exec(Program_, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
  for I := 1 to 50 do
  begin
    if not InUse(ExpandConstant('{app}\creative-island.exe')) then
      Break;
    Sleep(200);
  end;
end;

{ A copy that was only unzipped is asked, too: otherwise the new one would not start beside it. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  ExtractTemporaryFile('creative-island.exe');
  Quit(ExpandConstant('{tmp}\creative-island.exe'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  App, Value: String;
  Code: Integer;
begin
  App := ExpandConstant('{app}\creative-island.exe');
  if CurUninstallStep = usUninstall then
  begin
    { AI agents must not go on calling a program that is gone }
    Exec(App, '--leave-agents', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Quit(App);
    if RegQueryStringValue(HKCU, RunKey, 'creative-island', Value) and (Pos(Lowercase(App), Lowercase(Value)) > 0) then
      RegDeleteValue(HKCU, RunKey, 'creative-island');
  end;
  if (CurUninstallStep = usPostUninstall) and
     (SuppressibleMsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES) then
  begin
    DelTree(ExpandConstant('{userappdata}\creative-island'), True, True, True);
    DelTree(ExpandConstant('{localappdata}\creative-island'), True, True, True);
  end;
end;
