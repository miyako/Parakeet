property executableName : Text
property target : Text

// Generic adapter: resolve the executable bundled in this component's
// Resources only. It never searches PATH, downloads or changes permissions.

Class constructor($executableName : Text; $target : Text)
	This.executableName:=$executableName
	This.target:=$target

Function get compiled()->$compiled : Boolean
	$compiled:=Is compiled mode

Function get platformName()->$platform : Text
	var $resolved : Object
	$resolved:=This._resolve()
	$platform:=$resolved.platform
	return $platform

Function resolve()->$file : 4D.File
	var $resolved : Object
	$resolved:=This._resolve()
	$file:=$resolved.file
	return $file

Function execute($arguments : Collection)->$result : Object
	var $resolved : Object
	If ($arguments=Null)
		return New object("ok"; False; "error"; New object("code"; "invalid_argument"; "message"; "Arguments collection is required"))
	End if
	$resolved:=This._resolve()
	If ($resolved.error#Null)
		return New object("ok"; False; "error"; $resolved.error)
	End if
	$result:=cs._Process.new().execute($resolved.file; $arguments)

Function _resolve()->$resolved : Object
	var $platform; $name : Text
	var $file : 4D.File
	$resolved:=New object("file"; Null; "platform"; ""; "error"; Null)
	If (Not(Match regex("^[a-z][a-z0-9-]{0,62}$"; This.executableName)))
		$resolved.error:=New object("code"; "invalid_argument"; "message"; "Executable name must be a CLI basename, not a path")
		return $resolved
	End if
	$name:=This.executableName
	Case of
		: (Is macOS)
			If ((This.target#"") & (This.target#"macOS-universal"))
				$resolved.error:=New object("code"; "unsupported_architecture"; "message"; "macOS requires macOS-universal")
				return $resolved
			End if
			$platform:="macOS"
		: (Is Windows)
			// Both Windows executables are genuine native builds. Windows ARM64
			// 4D itself is not part of this release's verified matrix, so the
			// ARM build is selectable but not advertised as tested.
			Case of
				: (This.target="Windows-x64")
					$platform:="Windows"
				: (This.target="Windows-arm64")
					$platform:="Windows-arm64"
				Else
					$resolved.error:=New object("code"; "unsupported_architecture"; "message"; "Explicit Windows-x64 or Windows-arm64 selection is required")
					return $resolved
			End case
			$name+=".exe"
		Else
			$resolved.error:=New object("code"; "unsupported_platform"; "message"; "Only macOS and Windows are supported")
			return $resolved
	End case
	$file:=Folder("/RESOURCES").folder("bin").folder($platform).file($name)
	If (Not($file.exists))
		$resolved.error:=New object("code"; "missing_executable"; "message"; $file.path)
		return $resolved
	End if
	$resolved.file:=File($file.platformPath; fk platform path)
	$resolved.platform:=$platform
	return $resolved
