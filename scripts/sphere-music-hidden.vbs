' Runs sphere-music with no console window. Used by the "SphereMusic" scheduled task.
' Waits for the server to exit and passes its exit code back, so restart-on-failure works.
Set sh = CreateObject("WScript.Shell")
Set fso = CreateObject("Scripting.FileSystemObject")
data = sh.ExpandEnvironmentStrings("%LOCALAPPDATA%") & "\sphere-music"
If Not fso.FolderExists(data) Then fso.CreateFolder(data)
sh.CurrentDirectory = data
cmd = "cmd /c """"" & data & "\bin\sphere-music.exe"" >> """ & data & "\server.log"" 2>&1"""
WScript.Quit sh.Run(cmd, 0, True)
