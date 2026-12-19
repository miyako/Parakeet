// Worker entry point: one process per streaming session. The session object
// owns the 4D.SystemWorker, so callbacks keep running after start() returned.

var $bridge : Object
var $session : cs._Session

$bridge:=$1
If (Value type($bridge)#Is object)
	// Nothing to report without a session bridge; the worker just ends.
Else
	$session:=cs._Session.new($bridge)
	$session.run()
End if
