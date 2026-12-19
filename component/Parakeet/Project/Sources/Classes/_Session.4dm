property _bridge : Object
property _cli : cs._CLI
property _process : cs._Process
property _buffer : Text
property _emitted : Boolean

// One streaming session, owned by the worker process created for it. The
// instance is also the `options` object of `4D.SystemWorker.new`, so 4D calls
// the `onData` / `onDataError` / `onTerminate` functions below.

Class constructor($bridge : Object)
	This._bridge:=$bridge
	This._buffer:=""
	This._emitted:=False
	This._cli:=cs._CLI.new("parakeet-cli"; "")
	This._process:=cs._Process.new()

Function run()->$result : Object
	var $file : 4D.File
	var $command : Text
	var $worker : 4D.SystemWorker
	var $previous : Text
	var CLI_LastErrors : Collection
	$file:=This._cli.resolve()
	If ($file=Null)
		return This._finish(Null; "The bundled parakeet-cli executable was not found")
	End if
	$command:=This._process.commandLine($file; This._bridge.arguments)
	If ($command="")
		return This._finish(Null; "The command line could not be built")
	End if
	This.currentDirectory:=$file.parent
	This.dataType:="text"
	This.encoding:="UTF-8"
	This.hideWindow:=True
	$previous:=Method called on error(ek local)
	CLI_LastErrors:=Null
	ON ERR CALL("_CaptureError"; ek local)
	$worker:=4D.SystemWorker.new($command; This)
	ON ERR CALL($previous; ek local)
	If ($worker=Null)
		return This._finish(Null; "4D could not launch the bundled parakeet-cli executable")
	End if
	// Wait in short slices so control requests (pause, resume, flush, stop,
	// terminate) are delivered while the CLI keeps streaming events.
	While (Not($worker.terminated))
		$worker.wait(0.2)
		This._drain($worker)
	End while
	$worker.wait(1)
	This._consume()
	This._bridge.exitCode:=$worker.exitCode
	This._bridge.stderr:=$worker.responseError
	return This._finish($worker; "")

// MARK:- SystemWorker callbacks

Function onData($worker : 4D.SystemWorker; $info : Object)
	This._buffer:=This._buffer+String($info.data)
	This._consume()

Function onDataError($worker : 4D.SystemWorker; $info : Object)
	This._bridge.stderr:=This._bridge.stderr+String($info.data)

Function onError($worker : 4D.SystemWorker; $info : Object)
	This._bridge.callbackError:=String($info.type)

Function onTerminate($worker : 4D.SystemWorker)
	This._consume()

// MARK:- protocol

Function _consume()
	var $index : Integer
	var $line : Text
	$index:=Position(Char(10); This._buffer)
	While ($index>0)
		$line:=Substring(This._buffer; 1; $index-1)
		This._buffer:=Substring(This._buffer; $index+1)
		This._dispatch($line)
		$index:=Position(Char(10); This._buffer)
	End while

Function _dispatch($line : Text)
	var $payload : Variant
	var $kind : Text
	var $previous : Text
	var CLI_LastErrors : Collection
	If (Length($line)=0)
		return
	End if
	If (Substring($line; Length($line); 1)=Char(13))
		$line:=Substring($line; 1; Length($line)-1)
	End if
	$previous:=Method called on error(ek local)
	CLI_LastErrors:=Null
	ON ERR CALL("_CaptureError"; ek local)
	$payload:=JSON Parse($line)
	ON ERR CALL($previous; ek local)
	If ((CLI_LastErrors#Null) | (Value type($payload)#Is object))
		// A malformed line is a protocol failure, not a quiet warning.
		This._bridge.state.status:="failed"
		This._bridge.state.errorJson:=JSON Stringify(New object("code"; "invalid_protocol"; "message"; "The CLI wrote a line that is not a JSON object"; "details"; $line); *)
		return
	End if
	$kind:=$payload.kind
	Case of
		: ($kind="ready")
			This._bridge.state.status:="running"
			This._bridge.state.session:=$payload.session
			This._bridge.state.model:=$payload.model
			This._bridge.state.backend:=$payload.backend
			This._bridge.state.source:=$payload.source
		: ($kind="final")
			This._bridge.transcript.push(JSON Stringify($payload; *))
			This._bridge.state.utteranceCount:=This._bridge.state.utteranceCount+1
		: ($kind="stats")
			If (Value type($payload.audioSeconds)#Is undefined)
				This._bridge.stats.audioSeconds:=$payload.audioSeconds
			End if
			If (Value type($payload.processedSeconds)#Is undefined)
				This._bridge.stats.processedSeconds:=$payload.processedSeconds
			End if
			If (Value type($payload.rtf)#Is undefined)
				This._bridge.stats.rtf:=$payload.rtf
			End if
		: ($kind="error")
			This._bridge.state.errorJson:=JSON Stringify($payload; *)
			If (Value type($payload.error)=Is object)
				If ($payload.error.fatal=True)
					This._bridge.state.status:="failed"
				End if
			End if
		: ($kind="warning")
			This._bridge.warnings.push(JSON Stringify($payload; *))
		: ($kind="stopped")
			This._bridge.state.status:="stopped"
			This._bridge.state.finished:=True
			This._bridge.stopped:=True
	End case
	This._emit("on"+This._capitalise($kind); $payload)

Function _capitalise($kind : Text)->$name : Text
	$name:=""
	If (Length($kind)>0)
		$name:=Uppercase(Substring($kind; 1; 1))+Substring($kind; 2)
	End if
	return $name

Function _emit($name : Text; $payload : Object)
	var $events : Object
	var $formula : Object
	$events:=This._bridge.events
	If (Value type($events[$name])#Is object)
		return
	End if
	$formula:=$events[$name]
	This._call($formula; $payload)

Function _call($formula : Object; $payload : Object)
	var $previous : Text
	var CLI_LastErrors : Collection
	$previous:=Method called on error(ek local)
	CLI_LastErrors:=Null
	ON ERR CALL("_CaptureError"; ek local)
	$formula.call($payload)
	ON ERR CALL($previous; ek local)
	If (CLI_LastErrors#Null)
		// A host callback must never break protocol parsing.
		This._bridge.callbackError:=JSON Stringify(CLI_LastErrors; *)
	End if

Function _drain($worker : 4D.SystemWorker)
	var $command : Text
	While (This._bridge.control.length>0)
		$command:=This._bridge.control.shift()
		Case of
			: ($command="terminate")
				$worker.terminate()
				return
			: ($command="stop")
				This._post($worker; "stop")
			: ($command="pause")
				This._post($worker; "pause")
			: ($command="resume")
				This._post($worker; "resume")
			: ($command="flush")
				This._post($worker; "flush")
		End case
	End while

Function _post($worker : 4D.SystemWorker; $command : Text)
	$worker.postMessage("{\"cmd\":\""+$command+"\"}"+Char(10))

Function _finish($worker : 4D.SystemWorker; $message : Text)->$result : Object
	var $exitCode : Variant
	var $status : Text
	$exitCode:=Null
	If ($worker#Null)
		$exitCode:=$worker.exitCode
	End if
	If (Not(This._bridge.stopped))
		Case of
			: ($exitCode=Null)
				$status:="terminated"
			: ($exitCode=0)
				$status:="stopped"
			Else
				$status:="failed"
		End case
		This._bridge.state.status:=$status
		If ($status="failed")
			If ($message="")
				$message:="The CLI exited with status "+String($exitCode)
			End if
			This._bridge.state.errorJson:=JSON Stringify(New object("code"; "cli_error"; "message"; $message; "details"; New object("exitCode"; $exitCode; "stderr"; This._bridge.stderr)); *)
		End if
		This._emit("onStopped"; New object("protocol"; 1; "kind"; "stopped"; "reason"; $status; "exitCode"; $exitCode))
	End if
	This._bridge.state.finished:=True
	This._bridge.finished:=True
	If (Value type(Storage._parakeet)=Is object)
		Storage._parakeet.remove(This._bridge.worker)
	End if
	return New object("ok"; True; "status"; This._bridge.state.status)
