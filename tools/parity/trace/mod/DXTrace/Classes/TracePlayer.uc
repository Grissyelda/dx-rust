//=============================================================================
// TracePlayer (DX RUST parity tracer): JC, driven by a scripted scenario instead of the keyboard.
// Start the original with ?Game=DXTrace.TraceGame?Class=DXTrace.TracePlayer?Scenario=<name>.
// The steps below are generated from tools/parity/trace/scenarios.txt by gen_mod.py: don't edit them here.
// Our own code; part of DX RUST (GPL-3.0-or-later).
//=============================================================================
class TracePlayer extends JCDentonMale;

struct TraceStep
{
	var string Scenario;
	var float T;
	var string Cmd;
	var float A;
	var float B;
	var float C;
};

var TraceStep Steps[1024];
var float BeginDelay;

var TraceLog Tracer;
var string ScenarioName;
var float StartTime;
var int NextStep;
var float InForward;
var float InStrafe;
var bool bInWalk;
var bool bInDuck;
var bool bInJump;
var bool bSetView;
var int InYaw;
var int InPitch;
var bool bEnded;

function string UrlOption(string URL, string Key)
{
	local int i;
	local string S;

	i = InStr(Caps(URL), "?" $ Caps(Key) $ "=");
	if (i < 0)
		return "";
	S = Mid(URL, i + Len(Key) + 2);
	i = InStr(S, "?");
	if (i >= 0)
		S = Left(S, i);
	return S;
}

event PostBeginPlay()
{
	Super.PostBeginPlay();
	ScenarioName = UrlOption(Level.GetLocalURL(), "Scenario");
	StartTime = -1;
	if (ScenarioName != "")
		Tracer = Spawn(class'TraceLog', self);
}

function DoStep(int i)
{
	local vector L;

	if (Steps[i].Cmd == "fwd")
		InForward = Steps[i].A;
	else if (Steps[i].Cmd == "strafe")
		InStrafe = Steps[i].A;
	else if (Steps[i].Cmd == "walk")
		bInWalk = Steps[i].A != 0;
	else if (Steps[i].Cmd == "duck")
		bInDuck = Steps[i].A != 0;
	else if (Steps[i].Cmd == "jump")
		bInJump = true;
	else if (Steps[i].Cmd == "view")
	{
		bSetView = true;
		InYaw = int(Steps[i].A);
		InPitch = int(Steps[i].B);
	}
	else if (Steps[i].Cmd == "tp")
	{
		L.X = Steps[i].A;
		L.Y = Steps[i].B;
		L.Z = Steps[i].C;
		SetLocation(L);
		Velocity = vect(0,0,0);
	}
	else if (Steps[i].Cmd == "end")
	{
		bEnded = true;
		if (Tracer != None)
			Tracer.Finish();
		ConsoleCommand("exit");
	}
}

function RunScenario()
{
	local float T;

	if (bEnded || Tracer == None)
		return;
	if (StartTime < 0)
	{
		if (Level.TimeSeconds < BeginDelay)
			return;
		StartTime = Level.TimeSeconds;
		Tracer.Begin(ScenarioName, StartTime);
	}
	T = Level.TimeSeconds - StartTime;
	while (NextStep < 1024 && Steps[NextStep].Cmd != "")
	{
		if (Steps[NextStep].Scenario == ScenarioName)
		{
			if (Steps[NextStep].T > T)
				break;
			DoStep(NextStep);
		}
		NextStep++;
	}
}

event PlayerInput(float DeltaTime)
{
	Super.PlayerInput(DeltaTime);
	if (ScenarioName == "")
		return;
	RunScenario();
	if (StartTime < 0 || bEnded)
		return;
	// Saturated like a held key: PlayerMove scales by 0.4 and the engine holds the result to AccelRate.
	aForward = InForward * 10000;
	aStrafe = InStrafe * 10000;
	aTurn = 0;
	aLookUp = 0;
	// DeusExPlayer: bIsWalking = (bRun != 0) with Always Run, else (bRun == 0); crouching walks too.
	if (bInWalk == bAlwaysRun)
		bRun = 1;
	else
		bRun = 0;
	if (bInDuck)
		bDuck = 1;
	else
		bDuck = 0;
	if (bInJump)
	{
		bPressedJump = true;
		bInJump = false;
	}
	if (bSetView)
	{
		ViewRotation.Yaw = InYaw;
		ViewRotation.Pitch = InPitch;
	}
}

defaultproperties
{
	BeginDelay=1.0
	Steps(0)=(Scenario="idle",T=10.000000,Cmd="end",A=0.000000,B=0.000000,C=0.000000)
	Steps(1)=(Scenario="run_forward",T=0.000000,Cmd="view",A=16384.000000,B=0.000000,C=0.000000)
	Steps(2)=(Scenario="run_forward",T=0.500000,Cmd="fwd",A=1.000000,B=0.000000,C=0.000000)
	Steps(3)=(Scenario="run_forward",T=3.500000,Cmd="fwd",A=0.000000,B=0.000000,C=0.000000)
	Steps(4)=(Scenario="run_forward",T=5.000000,Cmd="end",A=0.000000,B=0.000000,C=0.000000)
	Steps(5)=(Scenario="walk_forward",T=0.000000,Cmd="view",A=16384.000000,B=0.000000,C=0.000000)
	Steps(6)=(Scenario="walk_forward",T=0.500000,Cmd="walk",A=1.000000,B=0.000000,C=0.000000)
	Steps(7)=(Scenario="walk_forward",T=0.500000,Cmd="fwd",A=1.000000,B=0.000000,C=0.000000)
	Steps(8)=(Scenario="walk_forward",T=4.500000,Cmd="fwd",A=0.000000,B=0.000000,C=0.000000)
	Steps(9)=(Scenario="walk_forward",T=6.000000,Cmd="end",A=0.000000,B=0.000000,C=0.000000)
	Steps(10)=(Scenario="crouch_forward",T=0.000000,Cmd="view",A=16384.000000,B=0.000000,C=0.000000)
	Steps(11)=(Scenario="crouch_forward",T=0.500000,Cmd="duck",A=1.000000,B=0.000000,C=0.000000)
	Steps(12)=(Scenario="crouch_forward",T=1.000000,Cmd="fwd",A=1.000000,B=0.000000,C=0.000000)
	Steps(13)=(Scenario="crouch_forward",T=5.000000,Cmd="fwd",A=0.000000,B=0.000000,C=0.000000)
	Steps(14)=(Scenario="crouch_forward",T=5.500000,Cmd="duck",A=0.000000,B=0.000000,C=0.000000)
	Steps(15)=(Scenario="crouch_forward",T=7.000000,Cmd="end",A=0.000000,B=0.000000,C=0.000000)
	Steps(16)=(Scenario="brake",T=0.000000,Cmd="view",A=16384.000000,B=0.000000,C=0.000000)
	Steps(17)=(Scenario="brake",T=0.200000,Cmd="fwd",A=1.000000,B=0.000000,C=0.000000)
	Steps(18)=(Scenario="brake",T=1.700000,Cmd="fwd",A=0.000000,B=0.000000,C=0.000000)
	Steps(19)=(Scenario="brake",T=3.000000,Cmd="end",A=0.000000,B=0.000000,C=0.000000)
	Steps(20)=(Scenario="jump_still",T=0.500000,Cmd="jump",A=0.000000,B=0.000000,C=0.000000)
	Steps(21)=(Scenario="jump_still",T=2.500000,Cmd="jump",A=0.000000,B=0.000000,C=0.000000)
	Steps(22)=(Scenario="jump_still",T=4.500000,Cmd="end",A=0.000000,B=0.000000,C=0.000000)
	Steps(23)=(Scenario="jump_running",T=0.000000,Cmd="view",A=16384.000000,B=0.000000,C=0.000000)
	Steps(24)=(Scenario="jump_running",T=0.200000,Cmd="fwd",A=1.000000,B=0.000000,C=0.000000)
	Steps(25)=(Scenario="jump_running",T=1.000000,Cmd="jump",A=0.000000,B=0.000000,C=0.000000)
	Steps(26)=(Scenario="jump_running",T=2.500000,Cmd="fwd",A=0.000000,B=0.000000,C=0.000000)
	Steps(27)=(Scenario="jump_running",T=4.000000,Cmd="end",A=0.000000,B=0.000000,C=0.000000)
	Steps(28)=(Scenario="strafe_turns",T=0.000000,Cmd="view",A=0.000000,B=0.000000,C=0.000000)
	Steps(29)=(Scenario="strafe_turns",T=0.200000,Cmd="strafe",A=1.000000,B=0.000000,C=0.000000)
	Steps(30)=(Scenario="strafe_turns",T=1.200000,Cmd="view",A=16384.000000,B=0.000000,C=0.000000)
	Steps(31)=(Scenario="strafe_turns",T=2.200000,Cmd="strafe",A=-1.000000,B=0.000000,C=0.000000)
	Steps(32)=(Scenario="strafe_turns",T=3.200000,Cmd="view",A=32768.000000,B=0.000000,C=0.000000)
	Steps(33)=(Scenario="strafe_turns",T=4.200000,Cmd="strafe",A=0.000000,B=0.000000,C=0.000000)
	Steps(34)=(Scenario="strafe_turns",T=5.000000,Cmd="end",A=0.000000,B=0.000000,C=0.000000)
}
