//%attributes = {"invisible":true}
var $ignored : Integer
var $parameter; $name; $target : Text
var $folderPath; $stdout : Text
var $document; $request; $result; $report : Object
var $tool : cs.Parakeet.Transcriber
var $requestFile; $statusFile : 4D.File
var $renamedExecutable : 4D.File
var $invalid : Variant
var HOST_StatusFile : 4D.File
var HOST_Phase : Text
var HOST_PreviousHandler : Text
$ignored:=Get database parameter(User param value; $parameter)
If (Is Windows)
	$requestFile:=File($parameter; fk platform path)
Else
	$requestFile:=File($parameter; fk posix path)
End if
$request:=JSON Parse($requestFile.getText())
If (Is Windows)
	$statusFile:=File($request.status; fk platform path)
Else
	$statusFile:=File($request.status; fk posix path)
End if
$statusFile.setText("{\"success\":false,\"phase\":\"starting\"}")
HOST_StatusFile:=$statusFile
HOST_Phase:="constructor"
HOST_PreviousHandler:=Method called on error(ek local)
ON ERR CALL("Host_error"; ek local)
$target:="macOS-universal"
If (Is Windows)
	$target:="Windows-x64"
End if
$tool:=cs.Parakeet.Transcriber.new($target)
$report:=New object("success"; True; "finished"; False; "cases"; New collection)
$report.compiled:=$tool._cli.compiled
HOST_Phase:="renamed executable"
If (Is Windows)
	$renamedExecutable:=File($request.executable; fk platform path)
Else
	$renamedExecutable:=File($request.executable; fk posix path)
End if
$report.renamedExecutable:=cs.Parakeet._Process.new().execute($renamedExecutable; New collection("--version"))
If (Not($report.renamedExecutable.ok))
	$report.success:=False
End if
HOST_Phase:="feature cases"
If ($request.expectCompiled#$report.compiled)
	$report.success:=False
End if
$result:=$tool.version()
$report.version:=$result
$report.cases.push($result)
If (Not($result.ok))
	$report.success:=False
Else
	If ($result.value.version#"0.1.0")
		$report.success:=False
	End if
End if
$result:=$tool.backends()
$report.backends:=$result
$report.cases.push($result)
If (Not($result.ok))
	$report.success:=False
Else
	If ($result.value.backends.length<1)
		$report.success:=False
	End if
End if
HOST_Phase:="feature failure"
$result:=$tool.transcribeFile("/nonexistent/audio.wav"; New object("model"; "/nonexistent/model"))
$report.invalid:=$result
If ($result.ok | ($result.exitCode#3) | ($result.error.code#"cli_error"))
	$report.success:=False
End if
$result:=$tool.transcribeFile("/nonexistent/audio.wav"; New object("nosuchoption"; True))
$report.unknownOption:=$result
If ($result.ok | ($result.error.code#"invalid_option"))
	$report.success:=False
End if
$result:=$tool.transcribeFile(""; New object)
$report.noPath:=$result
If ($result.ok | ($result.error.code#"invalid_path"))
	$report.success:=False
End if
$result:=cs.Parakeet._CLI.new("missing-cli"; $target).execute(New collection("--version"))
$report.missingFunction:=$result
If ($result.ok | ($result.error.code#"missing_executable"))
	$report.success:=False
End if
HOST_Phase:="missing executable"
$result:=cs.Parakeet._CLI.new("missing-cli"; $target).execute(New collection("--version"))
$report.missing:=$result
If ($result.error.code#"missing_executable")
	$report.success:=False
End if
$result:=cs.Parakeet.Transcriber.new("unsupported-arm-target").version()
$report.unsupported:=$result
If ($result.error.code#"unsupported_architecture")
	$report.success:=False
End if
HOST_Phase:="launch failure"
$result:=cs.Parakeet._Process.new().execute($requestFile; New collection)
$report.launch:=$result
If ($result.error.code#"launch_failed")
	$report.success:=False
End if
HOST_Phase:="malformed protocol"
$result:=$tool._decode(New object("ok"; True; "stdout"; "not json"; "stderr"; ""; "exitCode"; 0); "version")
$report.protocol:=$result
If ($result.error.code#"invalid_protocol")
	$report.success:=False
End if
$report.protocolTypes:=New collection
For each ($name; New collection("{\"protocol\":true,\"version\":\"0.1.0\"}"; "{\"protocol\":false,\"version\":\"0.1.0\"}"))
	$result:=$tool._decode(New object("ok"; True; "stdout"; $name; "stderr"; ""; "exitCode"; 0); "version")
	$report.protocolTypes.push($result)
	If ($result.ok | ($result.error.code#"invalid_protocol"))
		$report.success:=False
	End if
End for each
$result:=$tool._decode(New object("ok"; True; "stdout"; "{\"protocol\":null,\"version\":\"0.1.0\"}"; "stderr"; ""; "exitCode"; 0); "version")
$report.protocolNull:=$result
If ($result.ok | ($result.error.code#"invalid_protocol"))
	$report.success:=False
End if
$report.protocolScalars:=New collection
For each ($name; New collection("true"; "false"; "null"; "1"; "[]"))
	$result:=$tool._decode(New object("ok"; True; "stdout"; $name; "stderr"; ""; "exitCode"; 0); "version")
	$report.protocolScalars.push($result)
	If ($result.ok | ($result.error.code#"invalid_protocol"))
		$report.success:=False
	End if
End for each
$result:=$tool._decode(New object("ok"; True; "stdout"; "{\"protocol\":1}"; "stderr"; ""; "exitCode"; 0); "version")
$report.missingField:=$result
If ($result.ok | ($result.error.code#"invalid_protocol"))
	$report.success:=False
End if
HOST_Phase:="File argument"
$result:=cs.Parakeet._CLI.new("parakeet-cli"; $target).execute(New collection("models"; "list"; "--cache-dir"; $requestFile))
$report.fileArgument:=$result
If (Not($result.ok))
	$report.success:=False
Else
	$document:=JSON Parse($result.stdout)
	If (Value type($document.models)=Is collection)
		// the CLI accepted the quoted File path as a cache directory
	Else
		$report.success:=False
	End if
End if
$report.rejectedArguments:=New collection
HOST_Phase:="scalar arguments"
For each ($invalid; New collection(123; 1.25; True; False; Null; Current date; Current time; New collection; New object))
	$result:=cs.Parakeet._Process.new().execute($requestFile; New collection($invalid))
	$report.rejectedArguments.push(New object("type"; Value type($invalid); "result"; $result))
	If ($result.ok | ($result.error.code#"invalid_argument"))
		$report.success:=False
	End if
End for each
$report.rejectedNul:=New collection
HOST_Phase:="NUL arguments"
For each ($name; New collection(Char(0)+"prefix"; "middle"+Char(0)+"suffix"; "trailing"+Char(0)))
	$result:=cs.Parakeet._Process.new().execute($requestFile; New collection($name))
	$report.rejectedNul.push($result)
	If ($result.ok | ($result.error.code#"invalid_argument"))
		$report.success:=False
	End if
End for each
$report.missingFile:=cs.Parakeet._Process.new().execute(Null; New collection)
$report.missingArguments:=cs.Parakeet._Process.new().execute($requestFile; Null)
If ($report.missingFile.ok | ($report.missingFile.error.code#"invalid_argument"))
	$report.success:=False
End if
If ($report.missingArguments.ok | ($report.missingArguments.error.code#"invalid_argument"))
	$report.success:=False
End if
HOST_Phase:="Folder argument"
$result:=cs.Parakeet._CLI.new("parakeet-cli"; $target).execute(New collection("models"; "list"; "--cache-dir"; $requestFile.parent))
$report.folderArgument:=$result
$folderPath:=$requestFile.parent.path
If (Is Windows)
	$folderPath:=$requestFile.parent.platformPath
End if
If (Not($result.ok))
	$report.success:=False
Else
	// the CLI echoes the Folder path it received; both sides may carry a
	// trailing separator, so compare the trimmed values
	$document:=JSON Parse($result.stdout)
	$stdout:=Host_trim($document.cacheDir)
	If ($stdout#Host_trim($folderPath))
		$report.success:=False
	End if
End if
$report.finished:=True
ON ERR CALL(HOST_PreviousHandler; ek local)
$statusFile.setText(JSON Stringify($report))
HOST_StatusFile:=Null
HOST_Phase:=""
HOST_PreviousHandler:=""
QUIT 4D
