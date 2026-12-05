//=============================================================================
// TraceLog (DX RUST parity tracer): writes the trace lines to the game log, ten samples a second of game time.
//   DXTRACE <t> B <scenario> <map>
//   DXTRACE <t> P <x> <y> <z> <vx> <vy> <vz> <physics> <health> <head> <torso> <armL> <armR> <legL> <legR> <eye>
//   DXTRACE <t> N <name> <x> <y> <z> <vx> <vy> <vz> <physics> <state> <anim> <health>
//   DXTRACE <t> M <name> <x> <y> <z>            (movers, when they have moved half a unit)
//   DXTRACE <t> F <flag> <0|1>                  (bool flags as they change, checked every half second)
//   DXTRACE <t> E
// Our own code; part of DX RUST (GPL-3.0-or-later).
//=============================================================================
class TraceLog extends Info;

var TracePlayer P;
var string Scenario;
var float StartTime;
var float NextSample;
var float NextFlags;
var bool bRunning;

var Mover Movers[256];
var vector MoverAt[256];
var int NumMovers;

var name FlagNames[2048];
var byte FlagValues[2048];
var int NumFlags;

function Out(float T, string S)
{
	Log("DXTRACE " $ T $ " " $ S);
}

function string V(vector A)
{
	return A.X $ " " $ A.Y $ " " $ A.Z;
}

function Begin(string S, float T0)
{
	local Mover M;

	P = TracePlayer(Owner);
	Scenario = S;
	StartTime = T0;
	NextSample = 0;
	NextFlags = 0;
	bRunning = true;
	NumMovers = 0;
	foreach AllActors(class'Mover', M)
	{
		if (NumMovers < 256)
		{
			Movers[NumMovers] = M;
			MoverAt[NumMovers] = M.Location;
			NumMovers++;
		}
	}
	CheckFlags(0, false);
	Out(0, "B " $ S $ " " $ Left(string(Level), InStr(string(Level), ".")));
}

function Finish()
{
	if (bRunning)
	{
		Sample(Level.TimeSeconds - StartTime);
		Out(Level.TimeSeconds - StartTime, "E");
	}
	bRunning = false;
}

function CheckFlags(float T, bool bReport)
{
	local int it, i;
	local name N;
	local byte B;
	local bool bFound;

	if (P == None || P.FlagBase == None)
		return;
	it = P.FlagBase.CreateIterator(FLAG_Bool);
	while (P.FlagBase.GetNextFlagName(it, N))
	{
		B = byte(P.FlagBase.GetBool(N));
		bFound = false;
		for (i = 0; i < NumFlags; i++)
		{
			if (FlagNames[i] == N)
			{
				bFound = true;
				if (FlagValues[i] != B)
				{
					FlagValues[i] = B;
					if (bReport)
						Out(T, "F " $ N $ " " $ B);
				}
				break;
			}
		}
		if (!bFound && NumFlags < 2048)
		{
			FlagNames[NumFlags] = N;
			FlagValues[NumFlags] = B;
			NumFlags++;
			if (bReport)
				Out(T, "F " $ N $ " " $ B);
		}
	}
	P.FlagBase.DestroyIterator(it);
}

function Sample(float T)
{
	local ScriptedPawn SP;
	local int i;

	if (P != None)
		Out(T, "P " $ V(P.Location) $ " " $ V(P.Velocity) $ " " $ int(P.Physics) $ " " $ P.Health $ " "
			$ P.HealthHead $ " " $ P.HealthTorso $ " " $ P.HealthArmLeft $ " " $ P.HealthArmRight $ " "
			$ P.HealthLegLeft $ " " $ P.HealthLegRight $ " " $ P.EyeHeight);
	foreach AllActors(class'ScriptedPawn', SP)
		Out(T, "N " $ SP.Name $ " " $ V(SP.Location) $ " " $ V(SP.Velocity) $ " " $ int(SP.Physics) $ " "
			$ SP.GetStateName() $ " " $ SP.AnimSequence $ " " $ SP.Health);
	for (i = 0; i < NumMovers; i++)
	{
		if (Movers[i] != None && VSize(Movers[i].Location - MoverAt[i]) > 0.5)
		{
			MoverAt[i] = Movers[i].Location;
			Out(T, "M " $ Movers[i].Name $ " " $ V(MoverAt[i]));
		}
	}
}

event Tick(float DeltaTime)
{
	local float T;

	if (!bRunning)
		return;
	T = Level.TimeSeconds - StartTime;
	if (T + 0.0001 >= NextSample)
	{
		Sample(T);
		NextSample += 0.1;
	}
	if (T + 0.0001 >= NextFlags)
	{
		CheckFlags(T, true);
		NextFlags += 0.5;
	}
}

defaultproperties
{
	bHidden=True
}
