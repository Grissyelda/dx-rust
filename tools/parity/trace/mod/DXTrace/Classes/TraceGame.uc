//=============================================================================
// TraceGame (DX RUST parity tracer): the normal single-player game, but it accepts the player class from the
// URL (?Class=DXTrace.TracePlayer). The game always boots into its title map whatever the command line says, so
// TRACE_ORIGINAL.bat makes this the default game for the run and puts the scenario's URL in PendingURL; on any
// map started without a scenario, a TraceStarter opens that URL as soon as a player exists.
// Our own code; part of DX RUST (GPL-3.0-or-later).
//=============================================================================
class TraceGame extends DeusExGameInfo
	config;

var config string PendingURL;

function bool ApproveClass(class<playerpawn> SpawnClass)
{
	return true;
}

event PostBeginPlay()
{
	Super.PostBeginPlay();
	if (PendingURL != "" && InStr(Caps(Level.GetLocalURL()), "?SCENARIO=") < 0)
		Spawn(class'TraceStarter');
}
