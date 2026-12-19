property _cli : cs._CLI
property _target : Text
property _bridge : Object
property _epoch : Integer

// `cs.Parakeet.Transcriber` speaks the versioned CLI protocol described in
// Documentation/CLI.md. The one-shot methods run the CLI synchronously; the
// streaming methods hand the work to a dedicated worker process so host
// callbacks never block the caller.

Class constructor($target : Text)
	This._cli:=cs._CLI.new("parakeet-cli"; $target)
	This._target:=$target
	This._bridge:=Null
	This._epoch:=0

// MARK:- one-shot commands

Function version()->$result : Object
	return This._invoke(New collection("--version"); "version")

Function backends()->$result : Object
	return This._invoke(New collection("backends"); "backends")

Function devices()->$result : Object
	return This._invoke(New collection("devices"); "devices")

Function permission($request : Boolean)->$result : Object
	var $arguments : Collection
	$arguments:=New collection("permission")
	If ($request)
		$arguments.push("--request")
	End if
	return This._invoke($arguments; "status")

Function models($cacheDir : Text)->$result : Object
	var $arguments : Collection
	$arguments:=New collection("models"; "list")
	If ($cacheDir#"")
		$arguments.push("--cache-dir"; $cacheDir)
	End if
	return This._invoke($arguments; "models")

Function check($options : Object)->$result : Object
	var $built : Object
	$built:=This._arguments($options)
	If ($built.error#Null)
		return This._failure($built.error)
	End if
	$built.arguments.insert(0; "check")
	return This._invoke($built.arguments; "checks")

Function transcribeFile($path : Text; $options : Object)->$result : Object
	var $built : Object
	If (Value type($path)#Is text)
		return This._failure(New object("code"; "invalid_path"; "message"; "transcribeFile needs the path of one audio file"))
	End if
	If ($path="")
		return This._failure(New object("code"; "invalid_path"; "message"; "transcribeFile needs the path of one audio file"))
	End if
	$built:=This._arguments($options)
	If ($built.error#Null)
		return This._failure($built.error)
	End if
	$built.arguments.insert(0; "transcribe")
	$built.arguments.push("--input"; $path; "--format"; "json")
	return This._invoke($built.arguments; "text")

// MARK:- streaming session

Function start($options : Object; $events : Object)->$result : Object
	var $built : Object
	var $bridge : Object
	var $worker : Text
	If (This.isRunning())
		return This._failure(New object("code"; "already_running"; "message"; "Stop the current session before starting another one"))
	End if
	If (Value type($events)#Is object)
		return This._failure(New object("code"; "invalid_events"; "message"; "events must be an Object whose callbacks are Formulas"))
	End if
	var $eventsError : Object
	$eventsError:=This._eventsError($events)
	If ($eventsError#Null)
		return This._failure($eventsError)
	End if
	$built:=This._arguments($options)
	If ($built.error#Null)
		return This._failure($built.error)
	End if
	If (Not(Value type($options.model)=Is text))
		return This._failure(New object("code"; "invalid_option"; "message"; "options.model must be the path of an installed model directory"))
	End if
	If ($options.model="")
		return This._failure(New object("code"; "invalid_option"; "message"; "options.model must be the path of an installed model directory"))
	End if
	$built.arguments.insert(0; "serve")
	This._epoch:=This._epoch+1
	$worker:="parakeet-cli-"+String(This._epoch)+"-"+String(Random%1000000)
	$bridge:=New shared object()
	$bridge.epoch:=This._epoch
	$bridge.worker:=$worker
	$bridge.arguments:=This._sharedCollection($built.arguments)
	$bridge.events:=This._sharedEvents($events)
	$bridge.control:=New shared collection()
	$bridge.transcript:=New shared collection()
	$bridge.warnings:=New shared collection()
	$bridge.stats:=New shared object("audioSeconds"; 0; "processedSeconds"; 0; "rtf"; 0)
	$bridge.state:=New shared object("status"; "starting"; "epoch"; This._epoch; "session"; ""; "model"; ""; "backend"; ""; "source"; ""; "errorJson"; ""; "utteranceCount"; 0; "finished"; False)
	$bridge.stderr:=""
	$bridge.exitCode:=Null
	$bridge.stopped:=False
	$bridge.finished:=False
	$bridge.callbackError:=""
	This._bridge:=$bridge
	This._register($worker; $bridge)
	// The worker owns the SystemWorker; `start` returns while the CLI is still
	// loading the model. Only a valid ready event moves the state to running.
	CALL WORKER($worker; "_ParakeetServe"; $bridge)
	return New object("ok"; True; "value"; This.getStatus().value)

Function stop()->$result : Object
	return This._request("stop")

Function terminate()->$result : Object
	var $storage : Object
	var $key : Text
	var $bridge : Object
	var $terminated : Integer
	$storage:=This._storage()
	$terminated:=0
	If ($storage#Null)
		For each ($key; $storage)
			$bridge:=$storage[$key]
			If ((Value type($bridge)=Is object) & ($bridge.finished=False))
				$bridge.control.push("terminate")
				$terminated:=$terminated+1
				This._wait($bridge; 5)
			End if
		End for each
	End if
	This._bridge:=Null
	return New object("ok"; True; "value"; New object("terminated"; $terminated))

Function pause()->$result : Object
	return This._request("pause")

Function resume()->$result : Object
	return This._request("resume")

Function flush()->$result : Object
	return This._request("flush")

Function isRunning()->$running : Boolean
	var $status : Text
	var $status1 : Object
	$status1:=This.getStatus()
	$status:=$status1.value.status
	$running:=(($status="starting") | ($status="running") | ($status="paused") | ($status="stopping"))
	return $running

Function getStatus()->$result : Object
	var $bridge : Object
	var $state : Object
	$bridge:=This._current()
	If ($bridge=Null)
		return New object("ok"; True; "value"; New object("status"; "idle"; "epoch"; 0; "session"; ""; "model"; ""; "backend"; ""; "source"; ""; "error"; Null; "utteranceCount"; 0; "finished"; True))
	End if
	$state:=New object()
	$state.status:=$bridge.state.status
	$state.epoch:=$bridge.state.epoch
	$state.session:=$bridge.state.session
	$state.model:=$bridge.state.model
	$state.backend:=$bridge.state.backend
	$state.source:=$bridge.state.source
	$state.error:=Null
	If ($bridge.state.errorJson#"")
		$state.error:=JSON Parse($bridge.state.errorJson; Is object)
	End if
	$state.utteranceCount:=$bridge.state.utteranceCount
	$state.finished:=$bridge.state.finished
	return New object("ok"; True; "value"; $state)

Function getStats()->$result : Object
	var $bridge : Object
	$bridge:=This._current()
	If ($bridge=Null)
		return New object("ok"; False; "error"; New object("code"; "not_running"; "message"; "No session has been started"))
	End if
	return New object("ok"; True; "value"; New object("audioSeconds"; $bridge.stats.audioSeconds; "processedSeconds"; $bridge.stats.processedSeconds; "rtf"; $bridge.stats.rtf))

Function getTranscript()->$result : Object
	var $bridge : Object
	var $transcript : Collection
	var $line : Text
	$transcript:=New collection()
	$bridge:=This._current()
	If ($bridge#Null)
		For each ($line; $bridge.transcript)
			$transcript.push(JSON Parse($line; Is object))
		End for each
	End if
	return New object("ok"; True; "value"; $transcript)

Function clearTranscript()->$result : Object
	var $bridge : Object
	$bridge:=This._current()
	If ($bridge#Null)
		This._clearShared($bridge.transcript)
	End if
	return New object("ok"; True; "value"; True)

// MARK:- internals

Function _storage()->$storage : Object
	If (Value type(Storage._parakeet)#Is object)
		Storage._parakeet:=New shared object()
	End if
	$storage:=Storage._parakeet
	return $storage

Function _register($worker : Text; $bridge : Object)
	var $storage : Object
	$storage:=This._storage()
	$storage[$worker]:=$bridge

Function _current()->$bridge : Object
	var $value : Variant
	$value:=This._bridge
	If (Value type($value)#Is object)
		$bridge:=Null
	Else
		$bridge:=$value
	End if
	return $bridge

Function _request($command : Text)->$result : Object
	var $bridge : Object
	var $storage : Object
	var $key : Text
	var $requested : Integer
	$bridge:=This._current()
	If ($bridge=Null)
		// A fresh instance addresses any live session, so a host can stop work
		// from On Exit without keeping the object that started it.
		$requested:=0
		$storage:=This._storage()
		For each ($key; $storage)
			If ((Value type($storage[$key])=Is object) & ($storage[$key].finished=False))
				$storage[$key].control.push($command)
				$requested:=$requested+1
			End if
		End for each
		return New object("ok"; True; "value"; New object("requested"; $requested))
	End if
	If ($bridge.finished)
		return New object("ok"; False; "error"; New object("code"; "not_running"; "message"; "The session has already finished"))
	End if
	$bridge.control.push($command)
	If ($command="stop")
		$bridge.state.status:="stopping"
	End if
	return New object("ok"; True; "value"; This.getStatus().value)

Function _wait($bridge : Object; $seconds : Integer)
	var $deadline : Integer
	$deadline:=$seconds*10
	While (($bridge.finished=False) & ($deadline>0))
		DELAY PROCESS(Current process; 6)
		$deadline:=$deadline-1
	End while

Function _sharedCollection($collection : Collection)->$shared : Collection
	var $value : Variant
	$shared:=New shared collection()
	For each ($value; $collection)
		$shared.push($value)
	End for each
	return $shared

Function _sharedEvents($events : Object)->$shared : Object
	var $names : Collection
	var $name : Text
	$names:=This._eventNames()
	$shared:=New shared object()
	For each ($name; $names)
		If (Value type($events[$name])=Is object)
			$shared[$name]:=$events[$name]
		End if
	End for each
	return $shared

Function _eventNames()->$names : Collection
	$names:=New collection("onReady"; "onPartial"; "onFinal"; "onStatus"; "onSpeech"; "onSpeaker"; "onStats"; "onWarning"; "onError"; "onStopped")
	return $names

Function _eventsError($events : Object)->$error : Object
	var $names : Collection
	var $name : Text
	var $type : Integer
	$names:=This._eventNames()
	For each ($name; $names)
		$type:=Value type($events[$name])
		// Omitted callbacks are fine; anything else must be a Formula.
		If (($type#Is undefined) & ($type#Is null))
			If ($type#Is object)
				return New object("code"; "invalid_events"; "message"; "Event callback "+$name+" must be a Formula")
			End if
			If (Not(OB Instance of($events[$name]; 4D.Function)))
				return New object("code"; "invalid_events"; "message"; "Event callback "+$name+" must be a Formula")
			End if
		End if
	End for each
	return Null

Function _arguments($options : Object)->$built : Object
	var $names : Object
	var $key : Text
	var $value : Variant
	var $text : Text
	var $arguments : Collection
	$arguments:=New collection()
	$built:=New object("arguments"; $arguments; "error"; Null)
	If (Value type($options)#Is object)
		$built.error:=New object("code"; "invalid_options"; "message"; "options must be an Object")
		return $built
	End if
	$names:=This._optionNames()
	For each ($key; $options)
		If (Value type($names[$key])=Is undefined)
			$built.error:=New object("code"; "invalid_option"; "message"; "Unknown option \""+$key+"\"")
			return $built
		End if
		$value:=$options[$key]
		If (Value type($value)=Is null)
			// Null keeps the CLI default for this option.
		Else
			Case of
				: (Value type($value)=Is boolean)
					If ($value)
						$arguments.push($names[$key])
					End if
				: ((Value type($value)=Is real) | (Value type($value)=Is longint))
					$arguments.push($names[$key]; String($value))
				: (Value type($value)=Is text)
					$text:=$value
					If ($text="")
						$built.error:=New object("code"; "invalid_option"; "message"; "Option \""+$key+"\" cannot be empty")
						return $built
					End if
					$arguments.push($names[$key]; $text)
				Else
					$built.error:=New object("code"; "invalid_option"; "message"; "Option \""+$key+"\" must be Text, Number or Boolean")
					return $built
			End case
		End if
	End for each
	return $built

Function _optionNames()->$names : Object
	$names:=New object
	$names.model:="--model"
	$names.modelId:="--model-id"
	$names.modelType:="--model-type"
	$names.source:="--source"
	$names.input:="--input"
	$names.language:="--language"
	$names.backend:="--backend"
	$names.device:="--device"
	$names.threads:="--threads"
	$names.timestamps:="--timestamps"
	$names.diarization:="--diarization"
	$names.strategy:="--strategy"
	$names.chunkMs:="--chunk-ms"
	$names.vad:="--vad"
	$names.vadThresholdDb:="--vad-threshold-db"
	$names.vadMarginDb:="--vad-margin-db"
	$names.vadHangoverMs:="--vad-hangover-ms"
	$names.preRollMs:="--pre-roll-ms"
	$names.minUtteranceMs:="--min-utterance-ms"
	$names.maxUtteranceMs:="--max-utterance-ms"
	$names.partialIntervalMs:="--partial-interval-ms"
	$names.maxQueueMs:="--max-queue-ms"
	$names.statsIntervalMs:="--stats-interval-ms"
	$names.format:="--format"
	$names.output:="--output"
	$names.cacheDir:="--cache-dir"
	$names.logLevel:="--log-level"
	$names.offline:="--offline"
	$names.overwrite:="--overwrite"
	return $names

Function _clearShared($collection : Collection)
	var $length : Integer
	$length:=$collection.length
	If ($length>0)
		$collection.remove(0; $length)
	End if

Function _invoke($arguments : Collection; $field : Text)->$result : Object
	var $executed : Object
	$executed:=This._cli.execute($arguments)
	If (Not($executed.ok))
		return $executed
	End if
	return This._decode($executed; $field)

Function _failure($error : Object)->$result : Object
	return New object("ok"; False; "error"; $error)

Function _decode($result : Object; $field : Text)->$decoded : Object
	var $payload : Variant
	var $previous : Text
	var $parseErrors : Collection
	var CLI_LastErrors : Collection
	If (Not($result.ok))
		return $result
	End if
	$previous:=Method called on error(ek local)
	CLI_LastErrors:=Null
	ON ERR CALL("_CaptureError"; ek local)
	$payload:=JSON Parse($result.stdout)
	ON ERR CALL($previous; ek local)
	$parseErrors:=CLI_LastErrors
	CLI_LastErrors:=Null
	If (($parseErrors#Null) | (Value type($payload)#Is object))
		$result.ok:=False
		$result.error:=New object("code"; "invalid_protocol"; "message"; "CLI response must be a JSON object"; "details"; $parseErrors)
		return $result
	End if
	If ((Value type($payload.protocol)#Is real) & (Value type($payload.protocol)#Is longint))
		$result.ok:=False
		$result.error:=New object("code"; "invalid_protocol"; "message"; "Unsupported CLI protocol version")
		return $result
	End if
	If ($payload.protocol#1)
		$result.ok:=False
		$result.error:=New object("code"; "invalid_protocol"; "message"; "Unsupported CLI protocol version")
		return $result
	End if
	If (Value type($payload[$field])=Is undefined)
		$result.ok:=False
		$result.error:=New object("code"; "invalid_protocol"; "message"; "CLI response is missing \""+$field+"\"")
		return $result
	End if
	$result.value:=$payload
	$decoded:=$result
	return $decoded
