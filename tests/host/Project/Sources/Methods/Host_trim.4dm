//%attributes = {"invisible":true}
var $0; $1 : Text
// Trim trailing path separators so a File/Folder round trip compares equal.
$0:=$1
While ((Length($0)>1) & ((Substring($0; Length($0); 1)="/") | (Substring($0; Length($0); 1)="\\")))
	$0:=Substring($0; 1; Length($0)-1)
End while
