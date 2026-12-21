// Headless Puyolib oracle: plays a Legacy Source CPU-against-CPU match with a
// fixed seed and writes a JSONL golden trace on stdout.
//
// SPDX-License-Identifier: GPL-3.0-only
//
// Puyolib is compiled unmodified from the pinned Legacy Source commit (see
// LEGACY_COMMIT). This translation unit alone reads private members, via
// `#define private public`, and is linked with `-Wl,--wrap` on three
// Puyolib functions to see which Seat sends a message and where the v32
// floats could disagree with Build 31's x87 ones. Nothing here is shipped.
//
// Usage: oracle [--rule-set tsu|fever|fever15|efvs|tsu-offline|fever-offline|efvs-offline]
//               [--seed N] [--cpu-seed N]
//               [--ticks N] [--ids A,B] [--characters A,B] [--colors N]
//               [--target-point N] [--margin-time N] [--required-chain N]
//               [--puyo-to-clear N] [--fever-power N]
//               [--initial-fever-count N] [--spectate T1,T2,...]
//               [--hold-confirms T] [--pregame T1,T2,...]
//               [--highlights A,B] [--later-pick T1,T2,...] [--next-seed N]
//
// The `-offline` Rule Sets are the ones Legacy plays without a server
// (`TsuRuleSet`, `FeverRuleSet`, `EndlessFeverVsRuleSet`): nobody is connected, so no message
// is sent or awaited. The Seats are steered through the frontend's buttons,
// as a player's keyboard is, towards where Legacy's AI would drop the piece;
// each record lists the buttons held whenever they change (`"held"`, one bit
// mask per Seat: up 1, down 2, left 4, right 8, A 16, B 32), so the match can
// be played again from the buttons alone. They also carry what the garbage
// trays show: in each Seat's state, the pictures on its normal and its fever
// tray (`NuisanceTray::setImage`'s numbers, 1 for a single puyo to 6 for 720)
// and whether the normal one is darkened (`"trays"`); and in the record, the
// trays updated during the Tick, whether or not their pictures changed, which
// starts their bounce over (`"tray_updates"`, [normal, fever] per Seat: 0 not
// updated, 1 before the tray's `play` of this Tick, 2 after it).
//
// With --hold-confirms, no peer confirms a garbage drop before Tick T, so
// a Seat more than three drops ahead waits in WAITCONFIRMGARBAGE until
// then; from Tick T on, every drop is confirmed at once again.
//
// With --spectate, the output is a spectate fixture instead of a trace (see
// tests/fixtures/spectate/): one line `<tick> <seat> <text>` per message a
// Seat sent, the same messages a trace lists, and after each listed Tick
// each Seat's `spectate|` snapshot, as `Game::sendUpdate` writes it.
//
// With --pregame, the output is a spectate fixture of the Game before its
// first Match: at Tick 0 each Seat's snapshot as the Game is created and
// its players are bound (a Room waiting for its first Match, in character
// select, or a Spectator just bound to a Seat: none of these touches the
// Player). The Game's next-list seed is still Puyolib's own draw from the
// CPU seed (`Game::initGame`), not an agreed one. In a Room where players
// choose their colours (--colors outside 3-5), `Game::resetPlayers` then
// starts the colour pick and each listed Tick T >= 1 gives the snapshots
// after the T-th `Game::playGame` of the pick. --highlights sets where
// each Seat's colour menu stands (default 2, 4 colours), as a player who
// moved it there; it shows from the pick's 25th frame. Seat 0 makes its
// pick by itself when the colour timer runs out; Seat 1 never picks.
//
// With --later-pick, the output is a spectate fixture of a later colour
// pick: the Match plays to its end (with --colors 3-5 as the colours both
// Seats played with, standing for a first pick's result), then the Room asks
// for the next pick (`Game::resetPlayers` with the colour pick on and
// --next-seed as the agreed seed, --highlights as above). Each listed Tick T
// gives the snapshots after the T-th `Game::playGame` of that pick; Tick 0 is
// right after the reset. Nothing of the Match is printed.

// Every standard header Puyolib uses comes first, so the access trick below
// only reaches Puyolib's own classes.
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <filesystem>
#include <fstream>
#include <functional>
#include <iostream>
#include <list>
#include <map>
#include <memory>
#include <set>
#include <sstream>
#include <string>
#include <unordered_map>
#include <utility>
#include <vector>

#include <unistd.h>

#define private public
#define protected public
#include "PVS_ENet/PVS_Client.h"
#include "Puyolib/AI.h"
#include "Puyolib/Game.h"
#include "Puyolib/OtherObjects.h"
#include "Puyolib/Player.h"
#include "Puyolib/RNG/LegacyPuyoRng.h"
#include "Puyolib/RNG/MersenneTwister.h"
#undef private
#undef protected

using namespace ppvs;

// ---------------------------------------------------------------- frontend

namespace {

struct NullImage final : FeImage {
	int width() override { return 512; }
	int height() override { return 512; }
	FePixel pixel(int, int) override { return { 0, 0, 0, 0 }; }
	bool error() override { return false; }
	void setFilter(FilterType) override { }
};

struct NullSound final : FeSound {
	void play() override { }
	void stop() override { }
};

struct NullText final : FeText {
	void draw(float, float) override { }
};

struct NullFont final : FeFont {
	FeText* render(const char*) override { return new NullText; }
};

// The buttons held on each Seat this Tick, in the `-offline` Rule Sets.
FeInput g_held[2] = {};

// A frontend with no screen and no speakers. Its buttons are only pressed in
// the `-offline` Rule Sets; in the others the players steer through their AI,
// not through `inputState`.
struct NullFrontend final : Frontend {
	FeImage* loadImage(const char*) override { return new NullImage; }
	FeImage* loadImage(const std::string&) override { return new NullImage; }
	FeFont* loadFont(const char*, double) override { return new NullFont; }
	void pushMatrix() override { }
	void popMatrix() override { }
	void identity() override { }
	void translate(float, float, float) override { }
	void rotate(float, float, float, float) override { }
	void scale(float, float, float) override { }
	ViewportGeometry viewport() override { return { 640, 480 }; }
	bool hasShaders() override { return false; }
	FeShader* loadShader(const char*) override { return nullptr; }
	void setBlendMode(BlendingMode) override { }
	void setColor(int, int, int, int) override { }
	void unsetColor() override { }
	void setDepthFunction(DepthFunction) override { }
	void clearDepth() override { }
	void enableAlphaTesting(float) override { }
	void disableAlphaTesting() override { }
	void drawRect(FeImage*, double, double, double, double) override { }
	void clear() override { }
	void swapBuffers() override { }
	FeSound* loadSound(const char*) override { return new NullSound; }
	FeSound* loadSound(const std::string&) override { return new NullSound; }
	void musicEvent(FeMusicEvent) override { }
	void musicVolume(float, bool) override { }
	FeInput inputState(int seat) override { return g_held[seat]; }
};

// ------------------------------------------------------------ trace state

Game* g_game = nullptr;
// The Seat whose `Player::play` is running, or -1.
int g_playing = -1;
// What happened this Tick: outbound messages and x87 notes.
std::vector<std::pair<int, std::string>> g_out;
std::vector<std::pair<int, std::string>> g_x87;

int seatOf(const Player* p)
{
	for (size_t i = 0; i < g_game->m_players.size(); i++) {
		if (g_game->m_players[i] == p)
			return static_cast<int>(i);
	}
	return -1;
}

} // namespace

// ------------------------------------------------------- network stand-in
//
// Puyolib only uses the concrete `PVS_Client` for these calls, all behind
// `Game::m_connected`. Game messages are captured; the rest is lobby
// traffic a match never needs.

PVS_Client::PVS_Client() = default;
PVS_Client::~PVS_Client() = default;

void PVS_Client::sendToChannel(unsigned char, const std::string& message, const std::string&) const
{
	g_out.emplace_back(g_playing, message);
}

void PVS_Client::sendToChannel(unsigned char, const char* message, const char*) const
{
	g_out.emplace_back(g_playing, message);
}

void PVS_Client::sendToServer(unsigned char, const char*) const { }
void PVS_Client::sendToPeer(unsigned char, const std::string&, const std::string&, unsigned int) const { }
void PVS_Client::requestChannelDescription(const std::string&, const std::string&) const { }
PVS_Peer* PVS_Client::getPVS_Peer() const { return nullptr; }
PVS_ChannelManager::PVS_ChannelManager()
	: useReferences(false)
{
}
PVS_Channel* PVS_ChannelManager::getChannel(const std::string&) const { return nullptr; }
int PVS_ChannelManager::getStatus(const std::string&, PVS_Peer*) const { return 0; }

namespace {

struct Network final : PVS_Client {
	void onConnect() override { }
	void onDisconnect() override { }
	void onNameSet() override { }
	void onNameDenied() override { }
	void onChannelJoined() override { }
	void onChannelDenied() override { }
	void onChannelLeft() override { }
	void onGetPeerList(std::vector<std::string>*) override { }
	void onGetChannelList(std::vector<std::string>*, std::vector<std::string>*) override { }
	void onMessageServer() override { }
	void onMessageChannel() override { }
	void onMessageChannelPeer() override { }
	void onRawMessageChannel() override { }
	void onRawMessageChannelPeer() override { }
	void onPeerJoinedChannel() override { }
	void onPeerLeftChannel() override { }
	void onChannelCreated() override { }
	void onChannelDestroyed() override { }
	void onChannelDescription() override { }
	void onPeerStatus() override { }
	void onError() override { }
};

} // namespace

// ------------------------------------------------------------------ wraps
//
// Linked with -Wl,--wrap=<symbol>: Puyolib's calls from other translation
// units land here first.

extern "C" {

// `Player::play` calls this first for every Seat that is not ONLINE, so it
// marks whose messages follow.
void __real__ZN4ppvs5Field15animateParticleEv(Field*);
void __wrap__ZN4ppvs5Field15animateParticleEv(Field* f)
{
	g_playing = seatOf(f->m_player);
	__real__ZN4ppvs5Field15animateParticleEv(f);
}

// `Player::destroyPuyos` shows the chain word in the same Tick, just before
// it works out the link's attack (`m_eq`). The v32 source computes it in
// `float`; Build 31's x87 code keeps the intermediates in extended
// precision, which the Rust port does in `double`. Note every link where
// the two disagree.
void __real__ZN4ppvs9ChainWord6showAtEffi(ChainWord*, float, float, int);
void __wrap__ZN4ppvs9ChainWord6showAtEffi(ChainWord* w, float x, float y, int n)
{
	for (size_t i = 0; i < g_game->m_players.size(); i++) {
		Player* p = g_game->m_players[i];
		if (p->m_chainWord != w || p->m_chain < g_game->m_currentRuleSet->m_requiredChain)
			continue;
		const int div = g_game->m_players.size() > 1 ? std::max(2, p->m_divider) : 2;
		const int units = p->m_currentScore / p->m_targetPoint;
		const float power = p->m_feverMode ? g_game->m_currentRuleSet->m_feverPower : 1.f;
		const int v32 = static_cast<int>(static_cast<float>(units) * power * 3.f / static_cast<float>(div + 1));
		const int x87 = static_cast<int>(static_cast<double>(units) * static_cast<double>(power) * 3.0 / static_cast<double>(div + 1));
		if (v32 != x87) {
			g_x87.emplace_back(static_cast<int>(i), "attack v32=" + std::to_string(v32) + " x87=" + std::to_string(x87));
		}
	}
	__real__ZN4ppvs9ChainWord6showAtEffi(w, x, y, n);
}

// Every Mersenne Twister draw, `int(n * genrand_real1())`: the garbage
// column bag, and in the Fever Rule Sets the piece, fever chain and fever
// colour streams. Build 31's x87 code gives one less when `y * n` is an
// exact multiple of 2^32 - 1 (y > 0). A piece or fever stream draw does not
// say its `n` here, so every `n` it could use is checked.
double __real__ZN15MersenneTwister13genrand_real1Ev(MersenneTwister*);
double __wrap__ZN15MersenneTwister13genrand_real1Ev(MersenneTwister* mt)
{
	const double r = __real__ZN15MersenneTwister13genrand_real1Ev(mt);
	if (g_game == nullptr)
		return r;
	const uint64_t y = static_cast<uint64_t>(std::llround(r * 4294967295.0));
	const auto exact = [y](uint64_t n) { return y > 0 && (y * n) % 4294967295ULL == 0; };
	const auto owns = [mt](PuyoRng* rng) {
		auto* legacy = dynamic_cast<LegacyPuyoRng*>(rng);
		return legacy != nullptr && legacy->m_mt == mt;
	};
	for (size_t i = 0; i < g_game->m_players.size(); i++) {
		Player* p = g_game->m_players[i];
		if (p->m_rngNuisanceDrop == mt) {
			const uint64_t n = p->m_nuisanceList.empty() ? 6 : p->m_nuisanceList.size();
			if (exact(n))
				g_x87.emplace_back(static_cast<int>(i), "nuisance y=" + std::to_string(y) + " n=" + std::to_string(n));
		} else if (owns(p->m_rngNextList) || owns(p->m_rngFeverChain) || owns(p->m_rngFeverColor)) {
			for (const uint64_t n : { 3, 4, 5, 12 }) {
				if (exact(n))
					g_x87.emplace_back(static_cast<int>(i), "stream y=" + std::to_string(y) + " n=" + std::to_string(n));
			}
		}
	}
	return r;
}

} // extern "C"

// ----------------------------------------------------------------- output

namespace {

std::string jsonString(const std::string& s)
{
	std::string out = "\"";
	for (const char c : s) {
		if (c == '"' || c == '\\') {
			out += '\\';
			out += c;
		} else if (static_cast<unsigned char>(c) < 0x20) {
			char buf[8];
			std::snprintf(buf, sizeof buf, "\\u%04x", c);
			out += buf;
		} else {
			out += c;
		}
	}
	return out + "\"";
}

// Rows bottom first, 6 cells each: `.` empty, `RGBYP` colours 0-4, `o`
// nuisance, `#` hard. Trailing empty cells are trimmed.
std::string board(Player* p)
{
	Field* f = p->m_activeField;
	std::string out;
	for (int y = 0; y < f->m_properties.gridY; y++) {
		for (int x = 0; x < f->m_properties.gridX; x++) {
			char c = '.';
			if (f->isPuyo(x, y)) {
				Puyo* puyo = f->get(x, y);
				switch (puyo->getType()) {
				case COLORPUYO:
					c = "RGBYP"[std::clamp(puyo->getColor(), 0, 4)];
					break;
				case NUISANCEPUYO:
					c = 'o';
					break;
				case HARDPUYO:
					c = '#';
					break;
				default:
					c = '?';
				}
			}
			out += c;
		}
	}
	out.erase(out.find_last_not_of('.') + 1);
	return out;
}

std::string nextList(Player* p)
{
	std::string out;
	for (const int c : p->m_nextList)
		out += "RGBYP"[std::clamp(c, 0, 4)];
	return out;
}

int loseWin(Player* p)
{
	return static_cast<int>(p->m_loseWin);
}

bool g_fever = false;
bool g_offline = false;

// The pictures a tray shows, one digit per sprite.
std::string trayImages(const NuisanceTray& tray)
{
	std::string out;
	for (const Sprite& s : tray.m_sprite) {
		const int col = s.m_subRectX / 32;
		const int row = s.m_subRectY / 32;
		if (!s.m_visible || s.m_subRectW == 0)
			continue;
		out += row == 12 ? static_cast<char>('0' + 15 - col) : static_cast<char>('0' + 16 - col);
	}
	return out;
}

// When a tray was updated this Tick, from its timer before and after it:
// `update` sets it to 0, `play` adds 1.5.
int trayUpdate(float before, const NuisanceTray& tray)
{
	if (tray.m_timer == 0)
		return 2;
	return tray.m_timer == 1.5f && before != 0 ? 1 : 0;
}

std::string seatState(Player* p)
{
	std::ostringstream o;
	o << "{\"phase\":" << static_cast<int>(p->m_currentPhase)
	  << ",\"board\":" << jsonString(board(p))
	  << ",\"next\":" << jsonString(nextList(p))
	  << ",\"score\":" << p->m_scoreVal
	  << ",\"cq\":" << p->m_normalGarbage.cq
	  << ",\"gq\":" << p->m_normalGarbage.gq
	  << ",\"lose_win\":" << loseWin(p);
	// The Fever Rule Sets' own state: fever mode, the gauge (`realCount`,
	// what offsets have earned), the fever chain length and the fever
	// garbage tray. The fever seconds are left out: they change every Tick
	// of a fever, and `fe` already tells when they ran out.
	if (g_fever) {
		o << ",\"fever\":" << (p->m_feverMode ? 1 : 0)
		  << ",\"fever_count\":" << p->m_feverGauge.getCount()
		  << ",\"fever_chain\":" << p->m_currentFeverChainAmount
		  << ",\"fever_cq\":" << p->m_feverGarbage.cq
		  << ",\"fever_gq\":" << p->m_feverGarbage.gq;
	}
	if (g_offline) {
		o << ",\"trays\":{\"normal\":" << jsonString(trayImages(p->m_normalTray))
		  << ",\"fever\":" << jsonString(trayImages(p->m_feverTray))
		  << ",\"dark\":" << (p->m_normalTray.m_darken ? "true" : "false") << "}";
	}
	o << "}";
	return o.str();
}

// Steers one Seat with buttons towards the drop Legacy's AI picks.
struct Steering {
	std::unique_ptr<AI> ai;
	bool steering = false;
	int timer = 0;

	// The buttons to hold in the coming Tick.
	FeInput hold(Player* p)
	{
		FeInput in = {};
		if (p->m_currentPhase != Phase::MOVE) {
			steering = false;
			return in;
		}
		MovePuyo& piece = p->m_movePuyo;
		if (!steering) {
			steering = true;
			timer = 0;
			if (!ai)
				ai = std::make_unique<AI>(p);
			// `AI::prepare` also releases Down, which belongs to the player.
			const int down = p->m_controls.m_down;
			ai->prepare(piece.getType(), piece.getColor1(), piece.getColor2());
			p->m_controls.m_down = down;
			ai->m_pinch = p->m_activeGarbage->gq > 0;
			ai->findLargest();
		}
		timer++;
		const int turned = piece.getType() == MovePuyoType::BIG ? piece.getColorBig()
																 : static_cast<int>(piece.getRotation());
		const int x = piece.getPosX1();
		// Each press is held one Tick, and let go for three.
		in.a = turned != ai->m_bestRot && timer % 4 == 0;
		in.left = x > ai->m_bestPos && timer % 4 == 2;
		in.right = x < ai->m_bestPos && timer % 4 == 2;
		in.down = (turned == ai->m_bestRot && x == ai->m_bestPos) || timer > 120;
		return in;
	}
};

int buttonMask(const FeInput& in)
{
	return in.up | in.down << 1 | in.left << 2 | in.right << 3 | in.a << 4 | in.b << 5;
}

struct Options {
	std::string ruleSet = "tsu";
	unsigned seed = 1;
	unsigned cpuSeed = 1;
	int ticks = 20000;
	std::vector<unsigned> ids { 1, 2 };
	std::vector<int> characters { ARLE, ARLE };
	int colors = 4;
	int targetPoint = 70;
	int marginTime = 192;
	int requiredChain = 0;
	int puyoToClear = 4;
	int feverPower = 100;
	int initialFeverCount = 0;
	std::vector<int> spectate;
	int holdConfirms = 0;
	std::vector<int> pregame;
	std::vector<int> highlights { 2, 2 };
	std::vector<int> laterPick;
	unsigned nextSeed = 77;
};

std::vector<int> intList(const char* s)
{
	std::vector<int> out;
	std::stringstream ss(s);
	std::string item;
	while (std::getline(ss, item, ','))
		out.push_back(std::stoi(item));
	return out;
}

Options parse(int argc, char** argv)
{
	Options o;
	for (int i = 1; i + 1 < argc; i += 2) {
		const std::string k = argv[i];
		const char* v = argv[i + 1];
		if (k == "--rule-set")
			o.ruleSet = v;
		else if (k == "--seed")
			o.seed = static_cast<unsigned>(std::stoul(v));
		else if (k == "--cpu-seed")
			o.cpuSeed = static_cast<unsigned>(std::stoul(v));
		else if (k == "--ticks")
			o.ticks = std::stoi(v);
		else if (k == "--ids") {
			o.ids.clear();
			for (int id : intList(v))
				o.ids.push_back(static_cast<unsigned>(id));
		} else if (k == "--characters")
			o.characters = intList(v);
		else if (k == "--colors")
			o.colors = std::stoi(v);
		else if (k == "--target-point")
			o.targetPoint = std::stoi(v);
		else if (k == "--margin-time")
			o.marginTime = std::stoi(v);
		else if (k == "--required-chain")
			o.requiredChain = std::stoi(v);
		else if (k == "--puyo-to-clear")
			o.puyoToClear = std::stoi(v);
		else if (k == "--fever-power")
			o.feverPower = std::stoi(v);
		else if (k == "--initial-fever-count")
			o.initialFeverCount = std::stoi(v);
		else if (k == "--spectate")
			o.spectate = intList(v);
		else if (k == "--hold-confirms")
			o.holdConfirms = std::stoi(v);
		else if (k == "--pregame")
			o.pregame = intList(v);
		else if (k == "--highlights")
			o.highlights = intList(v);
		else if (k == "--later-pick")
			o.laterPick = intList(v);
		else if (k == "--next-seed")
			o.nextSeed = static_cast<unsigned>(std::stoul(v));
		else {
			std::fprintf(stderr, "unknown option %s\n", k.c_str());
			std::exit(2);
		}
	}
	if (o.ruleSet != "tsu" && o.ruleSet != "fever" && o.ruleSet != "fever15" && o.ruleSet != "efvs"
		&& o.ruleSet != "tsu-offline" && o.ruleSet != "fever-offline" && o.ruleSet != "efvs-offline") {
		std::fprintf(stderr, "--rule-set is tsu, fever, fever15, efvs, tsu-offline, fever-offline or efvs-offline\n");
		std::exit(2);
	}
	if (o.ids.size() != 2 || o.characters.size() != 2 || o.highlights.size() != 2) {
		std::fprintf(stderr, "--ids, --characters and --highlights take two values\n");
		std::exit(2);
	}
	return o;
}

} // namespace

#ifndef LEGACY_COMMIT
#define LEGACY_COMMIT "unknown"
#endif

int main(int argc, char** argv)
{
	const Options opt = parse(argc, argv);

	// Puyolib prints asset misses to stdout; the trace goes to stdout, so
	// keep a handle on it and send everything else to stderr.
	std::FILE* trace = fdopen(dup(fileno(stdout)), "w");
	std::fflush(stdout);
	dup2(fileno(stderr), fileno(stdout));

	const bool offline = opt.ruleSet == "tsu-offline" || opt.ruleSet == "fever-offline" || opt.ruleSet == "efvs-offline";
	g_offline = offline;
	g_fever = opt.ruleSet != "tsu" && opt.ruleSet != "tsu-offline";
	RuleSetInfo rules(opt.ruleSet == "fever" ? Rules::FEVER_ONLINE
			: opt.ruleSet == "fever15"     ? Rules::FEVER15_ONLINE
			: opt.ruleSet == "efvs"        ? Rules::ENDLESSFEVERVS_ONLINE
			: opt.ruleSet == "tsu-offline" ? Rules::TSU
			: opt.ruleSet == "fever-offline" ? Rules::FEVER
			: opt.ruleSet == "efvs-offline" ? Rules::ENDLESSFEVERVS
										   : Rules::TSU_ONLINE);
	rules.numPlayers = 2;
	rules.colors = opt.colors;
	rules.targetPoint = opt.targetPoint;
	rules.marginTime = opt.marginTime;
	rules.requiredChain = opt.requiredChain;
	rules.puyoToClear = opt.puyoToClear;
	rules.feverPower = opt.feverPower;
	rules.initialFeverCount = opt.initialFeverCount;

	auto* settings = new GameSettings(rules);
	settings->numPlayers = 2;
	settings->numHumans = 2; // HUMAN Seats are the ones that send messages
	settings->useCpuPlayers = false;
	const bool pregame = !opt.pregame.empty();
	// A Room where players choose their colours; the match traces always
	// set the colours.
	settings->pickColors = pregame && (opt.colors < 3 || opt.colors > 5);
	settings->startWithCharacterSelect = false;
	settings->playSound = false;
	settings->playMusic = false;
	settings->recording = RecordState::NOT_RECORDING;
	settings->baseAssetDir = "/nonexistent/";
	settings->defaultPuyoCharacter = static_cast<PuyoCharacter>(opt.characters[0]);

	auto* debug = new DebugLog();
	auto* frontend = new NullFrontend;
	auto* game = new Game(settings, debug);
	g_game = game;
	auto* assets = new AssetManager(frontend, debug);
	assets->loadBundle(new FolderAssetBundle(frontend, new GameAssetSettings(settings)));
	// The Game draws its first next-list seed from `gRng` (`initGame`),
	// which its constructor seeded from the clock.
	if (pregame)
		gRng.init_genrand(opt.cpuSeed);
	game->initGame(frontend, assets);

	// The CPU AI and the cosmetic effects draw from `gRng`, which the Game
	// constructor seeds from the clock.
	gRng.init_genrand(opt.cpuSeed);

	Network network;
	game->m_network = &network;
	game->m_connected = !offline;
	game->m_channelName = "oracle";

	// `sendUpdate` writes the snapshot of `m_players[0]`, the player's own
	// Seat: each Seat takes that place in turn.
	auto snapshots = [&](int tick) {
		for (size_t s = 0; s < game->m_players.size(); s++) {
			std::swap(game->m_players[0], game->m_players[s]);
			const std::string snap = game->sendUpdate();
			std::swap(game->m_players[0], game->m_players[s]);
			std::fprintf(trace, "%d %zu %s\n", tick, s, snap.c_str());
		}
	};

	if (pregame) {
		for (size_t i = 0; i < 2; i++) {
			Player* p = game->m_players[i];
			p->bindPlayer("player" + std::to_string(i + 1), opt.ids[i], true);
			p->m_proposedRandomSeed = static_cast<int>(opt.seed);
			p->setCharacter(static_cast<PuyoCharacter>(opt.characters[i]));
		}
		if (std::find(opt.pregame.begin(), opt.pregame.end(), 0) != opt.pregame.end())
			snapshots(0);
		if (settings->pickColors) {
			for (size_t i = 0; i < 2; i++)
				game->m_players[i]->m_spiceSelect = opt.highlights[i];
			game->m_currentGameStatus = GameStatus::PLAYING;
			game->resetPlayers();
			const int last = *std::max_element(opt.pregame.begin(), opt.pregame.end());
			for (int t = 1; t <= last; t++) {
				g_out.clear();
				game->playGame();
				if (std::find(opt.pregame.begin(), opt.pregame.end(), t) != opt.pregame.end())
					snapshots(t);
			}
		}
		std::fclose(trace);
		std::_Exit(0);
	}

	for (size_t i = 0; i < 2; i++) {
		Player* p = game->m_players[i];
		p->bindPlayer("cpu" + std::to_string(i + 1), opt.ids[i], true);
		p->m_proposedRandomSeed = static_cast<int>(opt.seed);
		p->m_character = static_cast<PuyoCharacter>(opt.characters[i]);
		// Offline, steered by the frontend's buttons (`Steering`).
		if (offline)
			continue;
		// Steered by Legacy's own AI. The controller is marked ONLINE so
		// `Game::playGame` leaves its counters to the AI, as it does for CPU
		// Seats; the Seat itself stays HUMAN, so it sends what a player's
		// client sends.
		p->m_cpuAi = new AI(p);
		p->m_controls.m_type = ONLINE;
	}
	game->m_currentGameStatus = GameStatus::PLAYING;
	game->resetPlayers();

	// The Fever options only appear in Fever traces, so the Tsu traces stay
	// as they were.
	const bool laterPick = !opt.laterPick.empty();
	const bool spectate = !opt.spectate.empty() || laterPick;
	std::string feverOptions;
	if (g_fever) {
		feverOptions = ",\"fever_power\":" + std::to_string(opt.feverPower)
			+ ",\"initial_fever_count\":" + std::to_string(opt.initialFeverCount);
	}
	if (!spectate)
		std::fprintf(trace,
		"{\"oracle\":\"puyolib\",\"legacy_commit\":\"%s\",\"rule_set\":\"%s\",\"seed\":%u,\"cpu_seed\":%u,"
		"\"options\":{\"target_point\":%d,\"margin_time\":%d,\"required_chain\":%d,\"puyo_to_clear\":%d%s},"
		"\"seats\":[{\"character\":%d,\"colors\":%d,\"peer_id\":%u},{\"character\":%d,\"colors\":%d,\"peer_id\":%u}]}\n",
		LEGACY_COMMIT, opt.ruleSet.c_str(), opt.seed, opt.cpuSeed, opt.targetPoint, opt.marginTime, opt.requiredChain,
		opt.puyoToClear, feverOptions.c_str(),
		opt.characters[0], game->m_players[0]->m_colors, opt.ids[0],
		opt.characters[1], game->m_players[1]->m_colors, opt.ids[1]);

	// Each Seat's state as last written; `null` stands for it unchanged.
	std::vector<std::string> last(2);
	Steering steering[2];
	std::string lastHeld;
	int endTimer = -1;
	for (int t = 0; t < opt.ticks; t++) {
		g_out.clear();
		g_x87.clear();
		const int tick = game->m_data->matchTimer;
		std::vector<int> gqBefore;
		for (Player* p : game->m_players)
			gqBefore.push_back(p->m_normalGarbage.gq);

		std::string held;
		std::array<std::array<float, 2>, 2> trayTimers {};
		if (offline) {
			for (int i = 0; i < 2; i++)
				trayTimers[i] = { game->m_players[i]->m_normalTray.m_timer, game->m_players[i]->m_feverTray.m_timer };
			for (int i = 0; i < 2; i++)
				g_held[i] = steering[i].hold(game->m_players[i]);
			held = "[" + std::to_string(buttonMask(g_held[0])) + "," + std::to_string(buttonMask(g_held[1])) + "]";
		}

		g_playing = -1;
		game->playGame();
		g_playing = -1;

		// Each peer confirms a garbage drop at once with `d`, so the
		// three-turn confirm stall never holds a Seat back (unless
		// --hold-confirms holds the confirmations back for a while).
		if (tick >= opt.holdConfirms) {
			for (Player* p : game->m_players)
				p->m_waitForConfirm = 0;
		}
		// Likewise every peer confirms a loss with `o` as soon as it hears `l`.
		for (auto& m : g_out) {
			if (m.second != "l")
				continue;
			for (size_t i = 0; i < game->m_players.size(); i++) {
				if (static_cast<int>(i) != m.first)
					game->m_players[i]->m_loseConfirm = true;
			}
		}

		// Stop a little after someone has won, or everyone has lost. A
		// Seat that outlives its opponent wins only once its chain is over
		// (`checkWinner` in `CHECKALLCLEAR`), which in fever can be long
		// after the loss.
		bool finish = false;
		if (endTimer < 0) {
			bool won = false;
			bool allLost = true;
			for (Player* p : game->m_players) {
				won |= p->m_loseWin == LoseWinState::WIN;
				allLost &= p->m_loseWin == LoseWinState::LOSE || p->m_loseWin == LoseWinState::LOSEWAIT;
			}
			if (won || allLost)
				endTimer = 120;
		} else {
			finish = --endTimer == 0;
		}

		std::vector<std::pair<int, std::string>> out;
		// What a Remote Seat re-simulates from. In Tsu `m` and `q` only move
		// the piece on screen; in the Fever Rule Sets the last `m` of a turn
		// also turns a quadruplet, whose colours its `p` cannot place alone.
		for (auto& m : g_out) {
			const std::string& s = m.second;
			if (s.rfind("p|", 0) == 0 || s.rfind("g|", 0) == 0 || s == "n" || s == "l"
				|| s == "fe" || s == "fc" || s == "fo" || (g_fever && s.rfind("m|", 0) == 0))
				out.push_back(m);
		}
		if (spectate) {
			for (auto& m : out) {
				if (!laterPick)
					std::fprintf(trace, "%d %d %s\n", tick, m.first, m.second.c_str());
			}
			if (std::find(opt.spectate.begin(), opt.spectate.end(), tick) != opt.spectate.end())
				snapshots(tick);
			if (finish)
				break;
			continue;
		}
		std::vector<std::string> now { seatState(game->m_players[0]), seatState(game->m_players[1]) };
		const bool heldChanged = held != lastHeld;
		lastHeld = held;
		std::string trayUpdates;
		if (offline) {
			for (int i = 0; i < 2; i++) {
				const Player* p = game->m_players[i];
				trayUpdates += (i ? ",[" : "[") + std::to_string(trayUpdate(trayTimers[i][0], p->m_normalTray)) + ","
					+ std::to_string(trayUpdate(trayTimers[i][1], p->m_feverTray)) + "]";
			}
			if (trayUpdates == "[0,0],[0,0]")
				trayUpdates.clear();
		}
		if (now == last && out.empty() && g_x87.empty() && !heldChanged && trayUpdates.empty()) {
			if (finish)
				break;
			continue;
		}
		std::string seats = "[";
		for (size_t i = 0; i < now.size(); i++)
			seats += (i ? "," : "") + (now[i] == last[i] ? std::string("null") : now[i]);
		seats += "]";
		last = now;

		std::ostringstream o;
		o << "{\"t\":" << tick;
		if (heldChanged)
			o << ",\"held\":" << held;
		if (!trayUpdates.empty())
			o << ",\"tray_updates\":[" << trayUpdates << "]";
		if (!out.empty()) {
			o << ",\"out\":[";
			for (size_t i = 0; i < out.size(); i++) {
				o << (i ? "," : "") << "[" << out[i].first << "," << jsonString(out[i].second) << "]";
			}
			o << "]";
			// A Seat that sends `n` with garbage due was forgiven: its piece
			// landed with nothing due, and the garbage came during its chain.
			std::vector<int> forgiven;
			for (auto& m : out) {
				if (m.second == "n" && m.first >= 0 && gqBefore[m.first] > 0)
					forgiven.push_back(m.first);
			}
			if (!forgiven.empty()) {
				o << ",\"forgiven\":[";
				for (size_t i = 0; i < forgiven.size(); i++)
					o << (i ? "," : "") << forgiven[i];
				o << "]";
			}
		}
		if (!g_x87.empty()) {
			o << ",\"x87\":[";
			for (size_t i = 0; i < g_x87.size(); i++) {
				o << (i ? "," : "") << "[" << g_x87[i].first << "," << jsonString(g_x87[i].second) << "]";
			}
			o << "]";
		}
		o << ",\"seats\":" << seats << "}\n";
		std::fputs(o.str().c_str(), trace);
		if (finish)
			break;
	}
	if (laterPick) {
		// The next colour pick of the Series.
		settings->pickColors = true;
		for (size_t i = 0; i < 2; i++) {
			game->m_players[i]->m_proposedRandomSeed = static_cast<int>(opt.nextSeed);
			game->m_players[i]->m_spiceSelect = opt.highlights[i];
		}
		g_out.clear();
		game->resetPlayers();
		const int last = *std::max_element(opt.laterPick.begin(), opt.laterPick.end());
		for (int t = 0; t <= last; t++) {
			if (t > 0) {
				g_out.clear();
				game->playGame();
			}
			if (std::find(opt.laterPick.begin(), opt.laterPick.end(), t) != opt.laterPick.end())
				snapshots(t);
		}
	}
	std::fclose(trace);
	// Puyolib's teardown is not exercised by its clients; skip it.
	std::_Exit(0);
}
