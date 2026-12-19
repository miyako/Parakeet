# _CLI (internal convention)

`cs._CLI.new(executableName : Text; target : Text)` is the reusable bundled
executable resolver. The host can technically access `cs.Parakeet._CLI`;
underscore naming is not true private access in 4D.

This resolves a standalone CLI for separate-process execution, not a native
4D plug-in. A plug-in must be installed in the host; this resolver and component
packaging cannot privately load/deploy it or satisfy that installation requirement.

`resolve() : 4D.File` returns the bundled executable, or `Null`; `platformName`
returns the resolved folder name. `execute(arguments : Collection) : Object`
selects `/RESOURCES/bin/macOS/<name>`, `/RESOURCES/bin/Windows/<name>.exe` or
`/RESOURCES/bin/Windows-arm64/<name>.exe`, checks existence, expands the virtual
File to a physical path using `File(file.platformPath; fk platform path)`, then
delegates to `_Process`. There is deliberately no PATH search, permission repair,
shell, download or queue.

macOS default/`macOS-universal` uses the two-slice executable. Windows requires
an explicit `Windows-x64` or `Windows-arm64` selection; an unknown target or OS
returns an explicit error. The Windows ARM64 executable is a genuine native
build, but 4D itself running natively on Windows ARM64 is not part of the
verified release matrix, so a host on that platform can keep using `Windows-x64`
under emulation. See [Transcriber](Transcriber.md) for the common result shape.

The read-only `compiled` Boolean evaluates `Is compiled mode` inside the
component. The release host fixture uses it to reject an interpreted fallback.
