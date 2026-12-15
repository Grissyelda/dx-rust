//=============================================================================
// TraceStarter (DX RUST parity tracer): opens TraceGame.PendingURL once a player exists on the map it was
// spawned on (the title map, when the game ignored the command-line URL).
// Our own code; part of DX RUST (GPL-3.0-or-later).
//=============================================================================
class TraceStarter extends Info;

var bool bSent;

event PostBeginPlay()
{
	SetTimer(0.25, true);
}

event Timer()
{
	local PlayerPawn P;

	if (bSent)
		return;
	foreach AllActors(class'PlayerPawn', P)
	{
		bSent = true;
		Log("DXTRACESTART open " $ class'TraceGame'.default.PendingURL);
		P.ConsoleCommand("open " $ class'TraceGame'.default.PendingURL);
		return;
	}
}
