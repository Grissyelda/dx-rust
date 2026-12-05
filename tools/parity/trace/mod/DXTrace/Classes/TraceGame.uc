//=============================================================================
// TraceGame (DX RUST parity tracer): the normal single-player game, but it accepts the player class from the
// URL (?Class=DXTrace.TracePlayer). Our own code; part of DX RUST (GPL-3.0-or-later).
//=============================================================================
class TraceGame extends DeusExGameInfo;

function bool ApproveClass(class<playerpawn> SpawnClass)
{
	return true;
}
