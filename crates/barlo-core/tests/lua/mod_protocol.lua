-- LuaJIT protocol/state-machine smoke test for the companion mod main loop.
-- Run from the repository root by tests/lua_mod.rs.
package.preload['barlo_client_json'] = function() return dofile('mod/barlo-client/src/json.lua') end
package.preload['barlo_client_config'] = function() return {enabled = true, allow_actions = false, ai_runs_count = false, poll_ms = 200} end
local B = {frame = 0, quiet = 0, __sig = 'sig1'}
function B.vanilla_state_name() return 'SELECTING_HAND' end
function B.quiet_now() return G.__quiet ~= false end
function B.is_decision_state() return true end
function B.stable_state() return true end
function B.is_control_state() return false end
function B.screen() return nil end
function B.is_win_screen() return false end
function B.control_info() return nil end
function B.state_signature() return B.__sig end
function B.state_table() return {state = 'SELECTING_HAND'} end
function B.is_pack_state() return false end
package.preload['barlo_client_state'] = function() return B end
package.preload['barlo_client_act'] = function() return dofile('mod/barlo-client/src/act.lua') end
local protect_calls = 0
package.preload['barlo_client_profile_guard'] = function() return {install_hooks = function() end, ensure = function(count) if not count then protect_calls = protect_calls + 1 end; return true end, release = function() end, protected = false} end

local files = {}
local time = 10.0
love = {
  filesystem = {
    read = function(name) return files[name] end,
    write = function(name, text) files[name] = text; return true end,
    remove = function(name) files[name] = nil; return true end,
  },
  timer = { getTime = function() return time end },
}
local function card(key, sort_id)
  return {key = key, sort_id = sort_id, config = {center_key = key}, ability = {}, highlighted = false}
end
local function area(cards)
  return {cards = cards, highlighted = {}, unhighlight_all = function(self) for _, c in ipairs(self.cards) do c.highlighted = false end; self.highlighted = {} end,
    add_to_highlighted = function(self, c) c.highlighted = true; self.highlighted[#self.highlighted+1] = c end,
    set_ranks = function(self) end}
end
local play_calls = 0
G = {
  VERSION = '1.0.1o', SETTINGS = {profile = '1', paused = false}, STATE_COMPLETE = true, buttons = {},
  STATES = {SELECTING_HAND=1, SHOP=2, BLIND_SELECT=3, ROUND_EVAL=4, TAROT_PACK=5, PLANET_PACK=6, SPECTRAL_PACK=7, STANDARD_PACK=8, BUFFOON_PACK=9, GAME_OVER=10},
  STATE = 1,
  GAME = {round_resets = {ante=1, blind_choices={Small='bl_small'}}, round=1, dollars=4, chips=0, blind_on_deck='Small',
    current_round = {hands_left=4, discards_left=3}, blind={name='Small'}, pack_choices=1, used_jokers={}, used_vouchers={}, tags={}, hands={}, pseudorandom={}, selected_back_key={key='b_red'}, selected_back={effect={center={key='b_red'}}}},
  hand = area({card('A',1), card('B',2)}),
  jokers = area({}), consumeables = area({}), shop_jokers = area({}), shop_vouchers = area({}), shop_booster = area({}), pack_cards = area({}),
  P_BLINDS = {}, blind_select_opts = {}, FUNCS = {},
  E_MANAGER = {queues = {base = {}}}, CONTROLLER = {locks = {}}, OVERLAY_MENU = nil,
  FUNCS = {play_cards_from_highlighted = function() play_calls = play_calls + 1; B.__sig = 'sig2'; return true end},
}
G.FUNCS.play_cards_from_highlighted = function() play_calls = play_calls + 1; B.__sig = 'sig2'; return true end

local sort_probes = 0
B.acquire_sort_evidence = function(allowed)
  assert(allowed)
  sort_probes = sort_probes + 1
  return false
end
local M = dofile('mod/barlo-client/main.lua')
files['barlo_config.json'] = '{"enabled":true,"allow_actions":true,"poll_ms":200}'
for i=1,3 do M.update(0.016); time = time + 0.016 end
assert(files['barlo_state.json'], 'state should be written')
assert(files['barlo_state.json']:find('"action_protocol":1', 1, true))
assert(sort_probes == 0, "existing config must not enable acquisition")
local original_state_table = B.state_table
B.state_table = function() return {state='SELECTING_HAND', az={public_run={version=2,known=true}}} end
time = time + 2.1; M.update(0.016)
assert(files['barlo_state.json']:find('"action_protocol":2', 1, true), 'known v2 journal must advertise ordered protocol')
B.state_table = original_state_table
time = time + 2.1; M.update(0.016)
assert(files['barlo_state.json']:find('"action_protocol":1', 1, true), 'unknown journal must retain legacy protocol')
files['barlo_config.json'] = '{"enabled":true,"allow_actions":true,"auto_sort_evidence":1,"poll_ms":200}'
time = time + 2.0
-- A pending command must execute before even considering automatic sorting.
local ordinary_play = G.FUNCS.play_cards_from_highlighted
G.FUNCS.play_cards_from_highlighted = function(...)
  assert(sort_probes == 0, 'pending command must precede evidence acquisition')
  return ordinary_play(...)
end
local sec, frac = math.modf(time)
local now = os.time() * 1000 + math.floor(frac * 1000 + 0.5)
files['barlo_cmd.json'] = string.format('{"protocol":1,"id":7,"ts_ms":%d,"action":{"type":"play","cards":[1]},"expected":{"mod_sig":"sig1","phase":"selecting_hand"}}', now)
for i=1,12 do M.update(0.016); time = time + 0.016 end
assert(play_calls == 1, 'play should execute once, got ' .. tostring(play_calls))
assert(files['barlo_cmd.json'] == nil, 'command should be consumed')
assert(files['barlo_cmd_ack.json'], 'ack should be written')
local ack = require('barlo_client_json').decode(files['barlo_cmd_ack.json'])
assert(ack.ok == true and ack.id == 7 and ack.settled == true, 'bad ack ' .. files['barlo_cmd_ack.json'])
assert(files['barlo_state.json']:find('"mod_sig":"sig2"', 1, true), 'state should refresh after action')
assert(sort_probes > 0, "explicit v1 Play opt-in should enable evidence acquisition")
G.FUNCS.play_cards_from_highlighted = ordinary_play
files['barlo_config.json'] = '{"enabled":true,"allow_actions":true,"auto_sort_evidence":2,"poll_ms":200}'
local probes_before = sort_probes
time = time + 2.0
M.update(0.016)
assert(sort_probes == probes_before, "unknown acquisition version must fail closed")


-- Sequence numbers are ignored when the mod signature still matches.
time = time + 0.05
sec, frac = math.modf(time)
now = os.time() * 1000 + math.floor(frac * 1000 + 0.5)
files['barlo_cmd.json'] = string.format('{"protocol":1,"id":9,"ts_ms":%d,"action":{"type":"play","cards":[1]},"expected":{"seq":999,"mod_sig":"sig2","phase":"selecting_hand"}}', now)
for i=1,12 do M.update(0.016); time = time + 0.016 end
assert(play_calls == 2, 'matching mod_sig should tolerate seq bump, got ' .. tostring(play_calls))
assert(files['barlo_cmd.json'] == nil)
local ack9 = require('barlo_client_json').decode(files['barlo_cmd_ack.json'])
assert(ack9.ok == true and ack9.id == 9, 'bad ack for seq-tolerant command')

-- Disabled actions: a fresh command must not execute.
files['barlo_config.json'] = '{"enabled":true,"allow_actions":false,"poll_ms":200}'
time = time + 2.0
for i=1,2 do M.update(0.016); time = time + 0.016 end
sec, frac = math.modf(time)
now = os.time() * 1000 + math.floor(frac * 1000 + 0.5)
files['barlo_cmd.json'] = string.format('{"protocol":1,"id":8,"ts_ms":%d,"action":{"type":"play","cards":[1]}}', now)
for i=1,5 do M.update(0.016); time = time + 0.016 end
assert(play_calls == 2, 'disabled mod must not execute actions')
assert(files['barlo_cmd.json'] ~= nil, 'disabled mod leaves command untouched')

-- Control screen (win screen): no observation, screen/control wrapper, and
-- continue_endless is accepted with the control phase even when quiet_now is
-- false (the game pauses itself behind the win overlay).
G.__quiet = false
local control_calls = 0
B.screen = function() return 'win_screen' end
B.is_control_state = function() return true end
B.is_decision_state = function() return false end
B.is_win_screen = function() return true end
B.control_info = function() return {screen = 'win_screen', back = 'b_red', stake = 8, ante = 8, won = true} end
B.state_table = function() error('no observation on control screen') end
B.__sig = 'sig3'
G.FUNCS.exit_overlay_menu = function() control_calls = control_calls + 1; B.__sig = 'sig4' end
files['barlo_config.json'] = '{"enabled":true,"allow_actions":true,"ai_runs_count":false,"poll_ms":200}'
time = time + 2.0
for i = 1, 5 do M.update(0.016); time = time + 0.016 end
assert(files['barlo_state.json']:find('"screen":"win_screen"', 1, true), 'control screen missing from wrapper')
assert(files['barlo_state.json']:find('"state":null', 1, true), 'control screen should have null state')
sec, frac = math.modf(time)
now = os.time() * 1000 + math.floor(frac * 1000 + 0.5)
files['barlo_cmd.json'] = string.format('{"protocol":1,"id":10,"ts_ms":%d,"action":{"type":"continue_endless"},"expected":{"mod_sig":"sig3","phase":"win_screen"}}', now)
for i = 1, 12 do M.update(0.016); time = time + 0.016 end
assert(control_calls == 1, 'continue_endless should execute once, got ' .. tostring(control_calls))
local ack10 = require('barlo_client_json').decode(files['barlo_cmd_ack.json'])
assert(ack10.ok == true and ack10.id == 10 and ack10.settled == true, 'bad control ack ' .. files['barlo_cmd_ack.json'])

-- Game over screen: start_new_run executes and acks.
local start_calls, delete_calls = 0, 0
B.screen = function() return 'game_over' end
B.is_control_state = function() return true end
B.is_decision_state = function() return false end
B.is_win_screen = function() return false end
B.control_info = function() return {screen = 'game_over', back = 'b_red', stake = 8, ante = 5, won = false} end
B.__sig = 'sig5'
G.STATE = G.STATES.GAME_OVER
G.P_CENTERS = { b_red = { key = 'b_red', set = 'Back' } }
G.SETTINGS = { paused = true }
G.GAME.challenge = nil
G.delete_run = function() delete_calls = delete_calls + 1 end
G.start_run = function(_, args) start_calls = start_calls + 1; G.started = args end
Back = function(center) return { center = center } end
time = time + 2.0
for i = 1, 5 do M.update(0.016); time = time + 0.016 end
sec, frac = math.modf(time)
now = os.time() * 1000 + math.floor(frac * 1000 + 0.5)
files['barlo_cmd.json'] = string.format('{"protocol":1,"id":110,"ts_ms":%d,"action":{"type":"start_new_run","back":"b_red","stake":8},"expected":{"mod_sig":"sig5","phase":"game_over"}}', now)
for i = 1, 5 do M.update(0.016); time = time + 0.016 end
assert(start_calls == 0 and delete_calls == 0, 'protected mode must require manual new run')
local protected_rejection = require('barlo_client_json').decode(files['barlo_cmd_ack.json'])
assert(protected_rejection.id == 110 and not protected_rejection.ok)
files['barlo_config.json'] = '{"enabled":true,"allow_actions":true,"ai_runs_count":true,"poll_ms":200}'
time = time + 2.0
for i = 1, 3 do M.update(0.016); time = time + 0.016 end
sec,frac=math.modf(time); now=os.time()*1000+math.floor(frac*1000+0.5)
files['barlo_cmd.json'] = string.format('{"protocol":1,"id":11,"ts_ms":%d,"action":{"type":"start_new_run","back":"b_red","stake":8},"expected":{"mod_sig":"sig5","phase":"game_over"}}', now)
for i = 1, 12 do M.update(0.016); time = time + 0.016 end
assert(delete_calls == 1 and start_calls == 1, 'start_new_run should execute once')
assert(G.started.stake == 8 and G.started.seed == nil)
local ack11 = require('barlo_client_json').decode(files['barlo_cmd_ack.json'])
assert(ack11.ok == true and ack11.id == 11 and ack11.settled == true, 'bad new-run ack ' .. files['barlo_cmd_ack.json'])

-- Asking the AI writes a fresh marker; the mod consumes it and protects the
-- run even without an action command. Stale markers are ignored.
protect_calls = 0
files['barlo_config.json'] = '{"enabled":true,"allow_actions":true,"ai_runs_count":false,"poll_ms":200}'
time = time + 2.0
for i=1,3 do M.update(0.016);time=time+0.016 end
time = time + 0.2
sec, frac = math.modf(time)
now = os.time() * 1000 + math.floor(frac * 1000 + 0.5)
files['barlo_ai_used'] = tostring(now)
for i = 1, 3 do M.update(0.016); time = time + 0.016 end
assert(protect_calls >= 1, 'fresh AI-used marker should protect the run')
assert(files['barlo_ai_used'] == nil, 'AI-used marker should be consumed')
protect_calls = 0
time = time + 0.2
sec, frac = math.modf(time)
now = os.time() * 1000 + math.floor(frac * 1000 + 0.5)
files['barlo_ai_used'] = tostring(now - 60000)
for i = 1, 3 do M.update(0.016); time = time + 0.016 end
assert(protect_calls == 0, 'stale AI-used marker should not protect')
assert(files['barlo_ai_used'] == nil, 'stale AI-used marker should be consumed')

-- A command must wait while quiet_now is false (e.g. round-eval row events
-- still pending); executing cash_out early removes G.round_eval and crashes
-- the game when those queued events fire.
G.STATE = G.STATES.ROUND_EVAL
B.screen = function() return nil end
B.is_control_state = function() return false end
B.is_decision_state = function() return true end
B.stable_state = function() return true end
B.quiet_now = function() return G.__quiet ~= false end
B.state_table = function() return {state = 'ROUND_EVAL'} end
B.__sig = 'sig6'
G.__quiet = false
local cash_calls = 0
G.FUNCS.cash_out = function() cash_calls = cash_calls + 1; B.__sig = 'sig7' end
files['barlo_config.json'] = '{"enabled":true,"allow_actions":true,"ai_runs_count":false,"poll_ms":200}'
time = time + 2.0
for i = 1, 5 do M.update(0.016); time = time + 0.016 end
sec, frac = math.modf(time)
now = os.time() * 1000 + math.floor(frac * 1000 + 0.5)
files['barlo_cmd.json'] = string.format('{"protocol":1,"id":12,"ts_ms":%d,"action":{"type":"cash_out"},"expected":{"mod_sig":"sig6","phase":"selecting_hand"}}', now)
for i = 1, 5 do M.update(0.016); time = time + 0.016 end
assert(cash_calls == 0, 'cash_out must not execute while quiet_now is false')
G.__quiet = true
for i = 1, 12 do M.update(0.016); time = time + 0.016 end
assert(cash_calls == 1, 'cash_out should execute once the game is quiet')
local ack12 = require('barlo_client_json').decode(files['barlo_cmd_ack.json'])
assert(ack12.ok == true and ack12.id == 12, 'bad quiet ack ' .. files['barlo_cmd_ack.json'])
print('main protocol ok')

-- A v5 action cannot run on loss of the witnessed history.
B.evidence = function() return {known=false,version=1} end
files['barlo_cmd.json'] = string.format('{"protocol":2,"id":13,"ts_ms":%d,"action":{"type":"cash_out"},"expected":{"mod_sig":"sig7"}}', now)
for i = 1, 5 do M.update(0.016); time = time + 0.016 end
local rejected = require('barlo_client_json').decode(files['barlo_cmd_ack.json'])
assert(rejected.id == 13 and rejected.protocol == 2 and not rejected.ok and cash_calls == 1)
B.evidence = function() return {known=true,version=2} end
files['barlo_cmd.json'] = string.format('{"protocol":2,"id":14,"ts_ms":%d,"action":{"type":"cash_out"},"expected":{"mod_sig":"sig7"}}', now)
for i = 1, 12 do M.update(0.016); time = time + 0.016 end
local accepted = require('barlo_client_json').decode(files['barlo_cmd_ack.json'])
assert(accepted.id == 14 and accepted.protocol == 2 and accepted.ok and cash_calls == 2)

local act = require("barlo_client_act")
B.evidence = function() return {known = true} end
G.hand = area({})
for i = 1, 24 do G.hand.cards[i] = card("hand", i) end
G.STATE = G.STATES.TAROT_PACK
local order = {}
for i = 1, 24 do order[i] = 25-i end
assert(not pcall(act.prepare, {type="reorder_hand", cards=order}))
assert(not pcall(act.prepare, {type="reorder_hand", cards={1,2}}, true))
act.execute(act.prepare({type="reorder_hand", cards=order}, true))
for i = 1, 24 do assert(G.hand.cards[i].sort_id == 25-i) end
G.pack_cards = area({card("c_death", 25)})
local death = act.prepare({type="pick", index=1, cards={1,3}}, true)
assert(death.cards[1]==1 and death.cards[2]==2 and G.hand.cards[1].sort_id==22)
G.STATE = G.STATES.ROUND_EVAL
G.jokers = area({card("one",1),card("two",2)})
assert(not pcall(act.prepare, {type="reorder_jokers",order={2,1}}))
assert(not pcall(act.prepare, {type="reorder_jokers",order={2,2}}, true))
act.execute(act.prepare({type="reorder_jokers",order={2,1}}, true))
assert(G.jokers.cards[1].sort_id==2)
act.execute(act.prepare({type="reorder_jokers",order={1,2}}, true))
B.evidence = function() return {known = false} end
assert(not pcall(act.prepare, {type="reorder_jokers",order={2,1}}, true))

-- The run journal is independent of the command protocol and of save data.
local bridge = dofile('mod/barlo-client/src/state.lua')
Game = {start_run = function(self) self.GAME = {round=0,round_resets={ante=1},tags={}}; self.STATE=self.STATES.BLIND_SELECT; self.sort_id=10; return true, 123 end}
G = setmetatable({P_CENTERS={}, P_TAGS={}, FUNCS = {}, GAME = {}, hand = area({}), jokers = area({}), SETTINGS={profile=1},STATES={BLIND_SELECT=1},STATE=1,sort_id=10}, {__index = Game})
G.FUNCS.select_blind = function() G.hand = area({card('a',1),card('b',2),card('c',3)}) end
G.FUNCS.play_cards_from_highlighted = function() return 'unchanged' end
bridge.install_evidence()
assert(not bridge.evidence().known)
G:start_run({savetext={}})
assert(not bridge.evidence().known)
local ok_start, extra = G:start_run({})
assert(ok_start and extra == 123 and bridge.evidence().count == 0)
G.FUNCS.select_blind()
assert(bridge.evidence().events[1].code == 'select')
G.hand.cards[1], G.hand.cards[2] = G.hand.cards[2], G.hand.cards[1]
bridge.order_evidence("reorder_hand")
G.hand.highlighted = {G.hand.cards[2],G.hand.cards[3]}
assert(G.FUNCS.play_cards_from_highlighted() == 'unchanged')
local ev = bridge.evidence()
assert(ev.count == 4 and ev.events[2].code == 'move_hand 1 0')
assert(ev.events[3].code == 'reorder_hand' and ev.events[4].code == 'play 6')
assert(bridge.evidence().count == 4)
G.hand.cards[1] = card('missing',9)
assert(not bridge.evidence().known)
G:start_run({})
assert(bridge.evidence().count == 0)
G.jokers = area({card("one",1),card("two",2)})
G:start_run({})
assert(bridge.evidence().count == 0)
G.jokers.cards[1],G.jokers.cards[2] = G.jokers.cards[2],G.jokers.cards[1]
bridge.order_evidence("reorder_jokers")
assert(bridge.evidence().count == 1 and bridge.evidence().events[1].code == "move_joker 1 0")
G:start_run({})
assert(bridge.evidence().count == 0)
bridge.order_evidence("reorder_jokers")
assert(bridge.evidence().count == 1 and bridge.evidence().events[1].code == "reorder_jokers")
G.P_CENTERS.changed = {set="Joker", unlocked=false}
assert(not bridge.evidence().known)
G:start_run({})
G.FUNCS.select_blind = nil
bridge.install_evidence()
assert(not bridge.evidence().known)
