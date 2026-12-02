// Wrap the unmodified upstream script; record states only after its success.
// This file runs under Windows Script Host's ECMAScript 3 implementation.
var shell = new ActiveXObject("WScript.Shell");
var env = shell.Environment("Process");
var fs = new ActiveXObject("Scripting.FileSystemObject");
function emit(state) {
    var stream = fs.OpenTextFile(env("OC_EZ_STATUS"), 8, true, 0);
    stream.WriteLine(state);
    stream.Close();
}
try {
    // Values are validated by the privileged helper; never evaluate JSON/code.
    var overrides = env("OC_EZ_NETWORK").split("\n");
    for (var i = 0; i < overrides.length; ++i) {
        var entry = overrides[i];
        if (!entry) continue;
        var equal = entry.indexOf("=");
        var key = entry.substring(0, equal);
        if (!/^(CISCO_SPLIT_INC(_[0-9]+_(ADDR|MASK|MASKLEN))?|CISCO_IPV6_SPLIT_INC(_[0-9]+_(ADDR|MASKLEN))?|CISCO_SPLIT_EXC|CISCO_IPV6_SPLIT_EXC|INTERNAL_IP[46]_DNS|CISCO_DEF_DOMAIN|CISCO_SPLIT_DNS)$/.test(key)) WScript.Quit(2);
        env(key) = entry.substring(equal + 1);
    }
    var reason = env("reason");
    if (reason == "attempt-reconnect") emit("reconnecting");
    if (reason == "disconnect") emit("stopping");
    var script = fs.BuildPath(fs.GetParentFolderName(WScript.ScriptFullName), "vpnc-script-win.js");
    var cscript = fs.BuildPath(env("SystemRoot"), "System32\\cscript.exe");
    var result = shell.Run('"' + cscript + '" //nologo /e:JScript "' + script + '"', 0, true);
    if (result != 0) { emit("failed"); WScript.Quit(result); }
    if (reason == "connect" || reason == "reconnect") emit("connected");
    if (reason == "disconnect") emit("disconnected");
} catch (error) {
    emit("failed");
    WScript.Quit(1);
}
