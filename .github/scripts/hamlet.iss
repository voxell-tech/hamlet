; Hamlet's installer for Windows, compiled by Inno Setup 6 from what
; package.sh staged. It installs for the account running it, so it
; asks for no administrator, and adds Hamlet to the Start menu.
;
; package.sh defines Version, Stage (the staged folder) and Icon.

[Setup]
; The installer's identity across versions: never change it, or an
; update installs beside the old one.
AppId={{D75DEEC3-5985-4793-AD98-2E2D59CAFE80}
AppName=Hamlet
AppVersion={#Version}
AppPublisher=Voxell
AppPublisherURL=https://github.com/voxell-tech/hamlet
AppSupportURL=https://github.com/voxell-tech/hamlet/issues
DefaultDirName={localappdata}\Programs\Hamlet
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\hamlet.ico
UninstallDisplayName=Hamlet
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[InstallDelete]
; An update replaces pi whole, so no module an older pi had is left.
Type: filesandordirs; Name: "{app}\pi"
; Likewise the IDE, its extensions and CEF's locales, so no file a
; newer one dropped is left.
Type: filesandordirs; Name: "{app}\web-ide"
Type: filesandordirs; Name: "{app}\web-ide-extensions"
Type: filesandordirs; Name: "{app}\locales"

[Icons]
Name: "{autoprograms}\Hamlet"; Filename: "{app}\hamlet_launch.exe"; IconFilename: "{app}\hamlet.ico"
Name: "{autodesktop}\Hamlet"; Filename: "{app}\hamlet_launch.exe"; IconFilename: "{app}\hamlet.ico"; Tasks: desktopicon

[Run]
; Hamlet opens with no HAMLET_SERVER or HAMLET_TOKEN, which a Setup run
; by an older Hamlet carries, and which would point it at a server that
; is gone.
Filename: "{cmd}"; Parameters: "/c ""set HAMLET_SERVER=& set HAMLET_TOKEN=& ""{app}\hamlet_launch.exe"""""; Description: "{cm:LaunchProgram,Hamlet}"; Flags: nowait postinstall skipifsilent runhidden
; An update Hamlet ran itself, silently, opens Hamlet again.
Filename: "{cmd}"; Parameters: "/c ""set HAMLET_SERVER=& set HAMLET_TOKEN=& ""{app}\hamlet_launch.exe"""""; Flags: nowait runhidden; Check: Relaunch

[UninstallRun]
; The server and the agents' commands hold the programs open. A server
; named in the environment would make "hamlet stop" refuse.
Filename: "{cmd}"; Parameters: "/c ""set HAMLET_SERVER=& set HAMLET_TOKEN=& ""{app}\hamlet.exe"" stop"""; Flags: runhidden waituntilterminated; RunOnceId: "StopServer"

[Code]
function SetEnvironmentVariable(Name, Value: String): Boolean;
  external 'SetEnvironmentVariableW@kernel32.dll stdcall';

// An update Hamlet ran itself comes from a window opened on a server,
// which an older Hamlet passes down in HAMLET_SERVER and HAMLET_TOKEN.
// They would make "hamlet stop" refuse, as it cannot stop a server
// elsewhere, so Setup would abort with no one to see it, and would
// send the Hamlet it opens again to a server that is gone. Setup works
// on the home's server, so it passes them on to none.
function InitializeSetup: Boolean;
begin
  SetEnvironmentVariable('HAMLET_SERVER', '');
  SetEnvironmentVariable('HAMLET_TOKEN', '');
  Result := True;
end;

function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|no}') = 'yes';
end;

var
  Installed: Boolean;

// A value as a PowerShell string in single quotes.
function Quoted(Value: String): String;
begin
  StringChangeEx(Value, '''', '''''', True);
  Result := '''' + Value + '''';
end;

// The programs of {app} that still run, which Setup cannot replace.
// Those with a window are asked to close it, and all get twenty
// seconds, for a window an older Hamlet is still closing and for
// helpers that leave after it.
// Empty when none does.
function Running(var Failed: Boolean): String;
var
  List, Script: String;
  Names: AnsiString;
  Code: Integer;
begin
  Result := '';
  Failed := False;
  List := ExpandConstant('{tmp}\running.txt');
  DeleteFile(List);
  Script := '$app = ' + Quoted(ExpandConstant('{app}') + '\') + '; '
    + '$under = { Get-Process -ErrorAction SilentlyContinue '
    + '| Where-Object { $_.Path -and $_.Path.StartsWith($app, '
    + '[StringComparison]::OrdinalIgnoreCase) } }; '
    + '& $under | ForEach-Object { $_.CloseMainWindow() | Out-Null }; '
    + 'for ($i = 0; $i -lt 40; $i++) { '
    + '$found = @(& $under); '
    + 'if ($found.Count -eq 0) { exit 0 }; '
    + 'Start-Sleep -Milliseconds 500 }; '
    + '($found | ForEach-Object { $_.ProcessName + '' ('' + $_.Id + '')'' }) '
    + '-join '', '' | Set-Content -Path ' + Quoted(List) + '; exit 1';
  if not Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
      '-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "'
      + Script + '"', '', SW_HIDE, ewWaitUntilTerminated, Code) then
    Failed := True
  else if Code <> 0 then
  begin
    Result := 'some of its programs';
    if LoadStringFromFile(List, Names) then
      Result := String(Names);
  end;
end;

// A running server holds its programs and Node open, so an update
// stops it first, and does not go on while it serves. Its agents
// carry on once Hamlet is opened again. A program of Hamlet that is
// still running, such as its window, fails the install here, before
// [InstallDelete] removes anything, so the old install is left whole.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Hamlet, Others: String;
  Code: Integer;
  Failed: Boolean;
begin
  Result := '';
  Hamlet := ExpandConstant('{app}\hamlet.exe');
  if not FileExists(Hamlet) then
    Exit;
  // Setup run by an older Hamlet carries HAMLET_SERVER and HAMLET_TOKEN,
  // which make "hamlet stop" refuse, so it runs without them.
  if not Exec(ExpandConstant('{cmd}'),
      '/c "set HAMLET_SERVER=& set HAMLET_TOKEN=& "' + Hamlet + '" stop"',
      '', SW_HIDE, ewWaitUntilTerminated, Code) then
  begin
    Result := 'Setup could not run "' + Hamlet + ' stop": '
      + SysErrorMessage(Code) + '. Close Hamlet and try again.';
    Exit;
  end;
  if Code <> 0 then
  begin
    Result := 'Hamlet''s server did not stop ("hamlet stop" exited with '
      + IntToStr(Code) + '). Run "hamlet stop" in a terminal to see '
      + 'why, then try again.';
    Exit;
  end;
  Others := Running(Failed);
  if Failed then
    Result := 'Setup could not check whether Hamlet is still running. '
      + 'Close Hamlet and try again.'
  else if Others <> '' then
    Result := 'Hamlet is still running (' + Trim(Others) + '). Close it '
      + 'and try again; nothing was changed.';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    Installed := True;
end;

// An update Hamlet ran itself that did not install opens the copy that
// is there again, which says that it did not update.
procedure DeinitializeSetup;
var
  Launch: String;
  Code: Integer;
begin
  Launch := ExpandConstant('{app}\hamlet_launch.exe');
  if Relaunch and not Installed and FileExists(Launch) then
    Exec(ExpandConstant('{cmd}'),
      '/c "set HAMLET_SERVER=& set HAMLET_TOKEN=& "' + Launch + '""',
      '', SW_HIDE, ewNoWait, Code);
end;
