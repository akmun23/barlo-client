-- Companion mod state dump. Adapted from upstream AnteZero mod/src/state.lua
-- (MIT, commit 4475dadcdebca50653143f1a6d8185f82c69ddc3); standalone
-- (Lovely-only, no Steamodded).
-- Original header: State dump: a port of H.state() from sim/oracle/lua/harness.lua. The
-- top-level keys/shape are identical so `canon::from_lua` (Rust) and
-- antezero_bridge.canon.from_lua (Python) consume it unchanged. Extra
-- information lives under the `az` key, which canon ignores.

local json = require("barlo_client_json")
local B = {}

local function vanilla_suit_original(v)
  return v
end

local function edition_of(c)
  return c.edition and c.edition.type or nil
end

-- The card's place in its area's highlight list, false if it is not
-- highlighted.
local function highlight_place(c)
  for i, h in ipairs(c.area and c.area.highlighted or {}) do
    if h == c then return i end
  end
  return false
end

local function card_info(c)
  local t = {
    key = c.config.center_key,
    sort_id = c.sort_id,
    edition = edition_of(c) or json.null,
    debuff = c.debuff or false,
    cost = c.cost,
    sell_cost = c.sell_cost,
    facing = c.facing,
  }
  if c.ability.set == 'Default' or c.ability.set == 'Enhanced' then
    t.card = c.config.card_key
    t.highlighted = highlight_place(c)
    t.seal = c.seal or json.null
    t.rank = c.base.id
    t.suit = c.base.suit
    t.bonus = c.ability.bonus
    t.perma_bonus = c.ability.perma_bonus
    t.times_played = c.base.times_played
    t.suit_nominal_original = vanilla_suit_original(c.base.suit_nominal_original)
  end
  t.base_cost = c.base_cost
  t.extra_cost = c.extra_cost
  t.added_to_deck = c.added_to_deck or false
  local ab = {}
  for kk, vv in pairs(c.ability) do
    local tv = type(vv)
    if tv == 'number' or tv == 'string' or tv == 'boolean' then ab[kk] = vv
    elseif tv == 'table' and kk == 'extra' then
      local e = {}
      for k3, v3 in pairs(vv) do if type(v3) ~= 'table' then e[k3] = v3 end end
      ab.extra = e
    end
  end
  ab.consumeable = nil
  t.ability = ab
  return t
end

local function area_info(area)
  local out = {__array = true}
  if area and area.cards then
    for i, c in ipairs(area.cards) do out[i] = card_info(c) end
  end
  return out
end

function B.vanilla_voucher(v)
  return v
end

-- The run's rules beyond its deck and stake (the importer refuses any it
-- does not have) and what the profile keeps out of the pools
-- (`get_current_pool`): the cards it has not unlocked, and the tags whose
-- prerequisite it has not discovered.
local function profile_locks(s)
  local POOLS = {Joker = true, Tarot = true, Planet = true, Spectral = true, Voucher = true}
  s.locked = {__array = true}
  for k, v in pairs(G.P_CENTERS) do
    if v.unlocked == false and POOLS[v.set] then s.locked[#s.locked+1] = k end
  end
  table.sort(s.locked)
  s.tags_locked = {__array = true}
  for k, v in pairs(G.P_TAGS) do
    if v.requires and not (G.P_CENTERS[v.requires] and G.P_CENTERS[v.requires].discovered) then s.tags_locked[#s.tags_locked+1] = k end
  end
  table.sort(s.tags_locked)
end

local function rules_and_profile(s, g)
  local m = {}
  for k, v in pairs(g.modifiers or {}) do
    if type(v) == 'table' then
      for k2, v2 in pairs(v) do m[k .. '.' .. tostring(k2)] = v2 end
    else
      m[k] = v
    end
  end
  s.modifiers = m
  s.challenge = g.challenge or json.null
  s.vouchers_in_shop = g.starting_params.vouchers_in_shop or json.null
  s.boosters_in_shop = g.starting_params.boosters_in_shop or json.null
  local p = g.starting_params -- what of it holds after the run's start (Steamodded adds the limits)
  s.starting_params = {ante_scaling = p.ante_scaling, no_faces = p.no_faces, erratic_suits_and_ranks = p.erratic_suits_and_ranks,
                       play_limit = p.play_limit or json.null, discard_limit = p.discard_limit or json.null}
  profile_locks(s)
end

-- What the game may leave nil, written as null: a dump without the key is
-- then refused.
local NILS = {
  'blind_on_deck', 'blind_selected', 'voucher', 'pack_cards', 'pack_choices', 'pack_interrupt', 'last_hand_played',
  'last_tarot_planet', 'dollar_buffer', 'temp_reroll_cost', 'temp_handsize', 'hand_real_limit', 'joker_real_limit',
  'consumable_real_limit', 'mail', 'consumeable_usage_total',
}
local BLIND_NILS = {'disabled', 'only_hand', 'discards_sub', 'hands_sub'}

local function nulls(t, keys)
  for _, k in ipairs(keys) do
    if t[k] == nil then t[k] = json.null end
  end
end

-- What a simulator built from the dump needs beyond the compared state
-- (see `sim::dump`), as the harness's H.state adds it.
local function sim_state(s, g)
  local function true_keys(t, keep)
    local out = {__array = true}
    for k, v in pairs(t or {}) do if v and (not keep or keep(v)) then out[#out+1] = k end end
    table.sort(out)
    return out
  end
  s.back = g.selected_back.effect.center.key
  s.stake = g.stake
  s.win_ante = g.win_ante
  s.sort_id = G.sort_id
  s.win_notified = g.win_notified or false
  s.dollar_buffer = g.dollar_buffer
  s.rental_rate = g.rental_rate
  s.perishable_rounds = g.perishable_rounds
  s.joker_rate = g.joker_rate
  s.joker_buffer = g.joker_buffer
  s.consumeable_buffer = g.consumeable_buffer
  s.consumeable_usage_total = g.consumeable_usage_total
  s.planets_used = true_keys(g.consumeable_usage, function(v) return v.set == 'Planet' end)
  s.shop_open = G.shop ~= nil
  s.shop_free = g.shop_free or false
  s.shop_d6ed = g.shop_d6ed or false
  s.first_shop_buffoon = g.first_shop_buffoon or false
  s.reroll_cost_increase = g.current_round.reroll_cost_increase
  s.temp_reroll_cost = g.round_resets.temp_reroll_cost
  s.temp_handsize = g.round_resets.temp_handsize
  s.round_bonus = {next_hands = g.round_bonus.next_hands, discards = g.round_bonus.discards}
  s.used_packs = {__array = true}
  for i, p in ipairs(g.current_round.used_packs or {}) do s.used_packs[i] = p end
  s.pack_interrupt = g.PACK_INTERRUPT and B.state_name(g.PACK_INTERRUPT)
  s.facing_blind = g.facing_blind or false
  s.last_blind_boss = (g.last_blind and g.last_blind.boss) or false
  s.bosses_used = g.bosses_used
  s.blind_selected = g.round_resets.blind and g.round_resets.blind.name
  s.orbital_choices = {__array = true}
  for ante, c in pairs(g.orbital_choices or {}) do
    s.orbital_choices[#s.orbital_choices+1] = {ante = ante, Small = c.Small or json.null, Big = c.Big or json.null, Boss = c.Boss or json.null}
  end
  table.sort(s.orbital_choices, function(a, b) return a.ante < b.ante end)
  s.idol_card = {rank = g.current_round.idol_card.rank, suit = g.current_round.idol_card.suit, id = g.current_round.idol_card.id or json.null}
  s.mail_card = {rank = g.current_round.mail_card.rank, id = g.current_round.mail_card.id or json.null}
  s.hand_real_limit = G.hand and G.hand.config.real_card_limit
  s.joker_real_limit = G.jokers and G.jokers.config.real_card_limit
  s.consumable_real_limit = G.consumeables and G.consumeables.config.real_card_limit
  if g.blind then
    s.blind.mult = g.blind.mult
    s.blind.triggered = g.blind.triggered or false
    s.blind.prepped = g.blind.prepped or false
    s.blind.hands = true_keys(g.blind.hands)
    s.blind.only_hand = g.blind.only_hand or nil
    s.blind.discards_sub = g.blind.discards_sub
    s.blind.hands_sub = g.blind.hands_sub
    nulls(s.blind, BLIND_NILS)
  end
  rules_and_profile(s, g)
  nulls(s, NILS)
end


function B.state_name(s)
  local names = {}
  for k, v in pairs(G.STATES or {}) do names[v] = k end
  return names[s] or tostring(s)
end

function B.vanilla_state_name()
  return B.state_name(G.STATE)
end

function B.is_pack_state(s)
  s = s or G.STATE
  local S = G.STATES or {}
  return s == S.TAROT_PACK or s == S.PLANET_PACK or s == S.SPECTRAL_PACK or s == S.STANDARD_PACK or s == S.BUFFOON_PACK
end

function B.blocking_pending()
  local n = 0
  local queues = G.E_MANAGER and G.E_MANAGER.queues
  local base = queues and queues.base or {}
  for _, ev in ipairs(base) do
    if ev.blocking then n = n + 1 end
  end
  return n
end

function B.stable_state()
  local s = G.STATE
  local S = G.STATES or {}
  if B.is_win_screen() then return true end
  if s == S.SELECTING_HAND then return G.STATE_COMPLETE and G.buttons ~= nil end
  if s == S.SHOP then return G.STATE_COMPLETE and G.shop ~= nil and G.shop_jokers ~= nil end
  if s == S.BLIND_SELECT then return G.STATE_COMPLETE and G.blind_select ~= nil end
  if s == S.ROUND_EVAL then return G.STATE_COMPLETE and G.round_eval ~= nil and G.GAME.current_round.dollars ~= nil end
  if B.is_pack_state(s) then
    return G.STATE_COMPLETE and G.pack_cards ~= nil and G.pack_cards.cards ~= nil and #G.pack_cards.cards > 0
  end
  if s == S.GAME_OVER then return G.STATE_COMPLETE == true end
  return false
end

function B.is_win_screen()
  local ok, res = pcall(function()
    return G and G.OVERLAY_MENU and G.STATE ~= (G.STATES and G.STATES.GAME_OVER)
      and G.OVERLAY_MENU.get_UIE_by_ID ~= nil
      and G.OVERLAY_MENU:get_UIE_by_ID('you_win_UI') ~= nil
  end)
  return ok and res == true
end

function B.screen()
  if not (G and G.GAME and G.STATES) then return nil end
  if G.STATE == G.STATES.GAME_OVER then return "game_over" end
  if B.is_win_screen() then return "win_screen" end
  return nil
end

function B.is_control_state()
  return B.screen() ~= nil
end

function B.control_info()
  local screen = B.screen()
  if not screen then return nil end
  local g = G.GAME
  local back = nil
  if g.selected_back and g.selected_back.effect and g.selected_back.effect.center then
    back = g.selected_back.effect.center.key
  elseif g.selected_back_key then
    back = g.selected_back_key.key
  end
  return {
    screen = screen,
    back = back,
    stake = g.stake,
    seed = g.pseudorandom and g.pseudorandom.seed or nil,
    ante = g.round_resets and g.round_resets.ante or nil,
    dollars = g.dollars,
    won = g.won,
    win_ante = g.win_ante,
    challenge = g.challenge,
  }
end

function B.quiet_now()
  if not (G and G.E_MANAGER and G.CONTROLLER and G.GAME) then return false end
  -- Win and game-over screens are control states: the game pauses itself and
  -- opens an overlay menu there, and its blocking events/locks may never clear
  -- while paused. Treat the stable control screen itself as quiet so commands
  -- (Endless Mode / Start new run) are still read and acknowledged.
  if B.screen() ~= nil then
    -- The game pauses on these screens, so pending stop_use decrements may
    -- never run and G.GAME.STOP_USE can stay non-zero. The stable control
    -- screen itself is settled.
    return B.stable_state()
  end
  if G.CONTROLLER.dragging and G.CONTROLLER.dragging.target then return false end
  local locked = false
  for _, v in pairs(G.CONTROLLER.locks or {}) do if v then locked = true end end
  local paused_or_menu = (G.SETTINGS and G.SETTINGS.paused) or G.OVERLAY_MENU ~= nil
  return B.blocking_pending() == 0 and not locked and B.stable_state()
    and (G.GAME.STOP_USE or 0) == 0 and not paused_or_menu
end

function B.is_decision_state()
  local s = G.STATE
  local S = G.STATES or {}
  if s == S.SELECTING_HAND or s == S.BLIND_SELECT or s == S.SHOP or s == S.ROUND_EVAL then return true end
  return B.is_pack_state(s)
end

function B.is_settled()
  return (B.quiet or 0) >= 3
end

function B.smods_only_rng(k)
  local patterns = {'^soul_smods_', '^small$', '^big$'}
  for _, pat in ipairs(patterns) do
    if tostring(k):find(pat) then return true end
  end
  return false
end

function B.is_bridge()
  return false
end

B.frame = B.frame or 0
B.quiet = B.quiet or 0
B.pack_size = B.pack_size
B.rearranges = B.rearranges or 0
B.rearrange_epoch = B.rearrange_epoch

-- Coarse state counters that do not change on a reorder but do change when
-- any other player action happens. Used to reset the consecutive-rearrange
-- counter even if an action was taken outside the companion mod.
function B.rearrange_epoch_key()
  local g = (G and G.GAME) or {}
  local hand = G and G.hand and G.hand.cards or {}
  local jokers = G and G.jokers and G.jokers.cards or {}
  local cons = G and G.consumeables and G.consumeables.cards or {}
  return table.concat({
    tostring(B.vanilla_state_name()), tostring(g.round_resets and g.round_resets.ante),
    tostring(g.round), tostring(g.hands_played), tostring(g.dollars), tostring(g.chips),
    tostring(g.pack_choices), tostring(#hand), tostring(#jokers), tostring(#cons),
  }, "|")
end

function B.note_action(reorder)
  local ep = B.rearrange_epoch_key()
  if reorder then
    if B.rearrange_epoch ~= nil and B.rearrange_epoch ~= ep then B.rearranges = 0 end
    B.rearrange_epoch = ep
    B.rearranges = math.min((B.rearranges or 0) + 1, 255)
  else
    B.rearranges = 0
    B.rearrange_epoch = ep
  end
end

-- Public-run protocol 1. The complete journal travels with each dump so a
-- restarted reader never depends on the polling interval or an old save.
local run, start_hook
local invalid_reason = "no witnessed run"
local invalid_prefix, invalid_matched_prefix
local resume_pending, last_valid_checkpoint
local checkpoint_store, checkpoint_generation = nil, 0
local function invalidate(reason)
  if run then
    invalid_prefix = run.events
    invalid_matched_prefix = run.last_matched_command_prefix
  end
  run = nil
  invalid_reason = reason
end
local hooks = {}
local simple = {
  select_blind = "select", skip_blind = "skip", reroll_boss = "reroll_boss",
  reroll_shop = "reroll", toggle_shop = "end_shop", cash_out = "cash_out",
  skip_booster = "skip_pack", sort_hand_suit = "sort 1", sort_hand_value = "sort 0",
}
local function record(code)
  assert(#run.events < 12000)
  local n = #run.events + 1
  run.events[n] = {n = n, code = code}
end

local function position(area, card)
  for i, c in ipairs(area and area.cards or {}) do
    if c == card then return i - 1 end
  end
end

-- Track physical positions by object identity, never by hidden face.
local function sync_area(name, area)
  local cards = area and area.cards or {}
  local prev = run[name]
  if prev then
    assert(#cards == #prev)
    for i, c in ipairs(cards) do
      if c ~= prev[i] then
        local j = i + 1
        while j <= #prev and prev[j] ~= c do j = j + 1 end
        assert(j <= #prev)
        record("move_" .. name .. " " .. (j-1) .. " " .. (i-1))
        table.insert(prev, i, table.remove(prev, j))
      end
    end
  else
    run[name] = {unpack(cards)}
  end
end

local function profile_state()
  local s = {}
  profile_locks(s)
  return {locked = s.locked, tags_locked = s.tags_locked}
end

local function profile_key(s)
  return table.concat(s.locked, ",") .. "|" .. table.concat(s.tags_locked, ",")
end

local function subset(next, previous)
  local known = {}
  for _, k in ipairs(previous) do known[k] = true end
  for _, k in ipairs(next) do if not known[k] then return false end end
  return true
end

local function sync_profile()
  local current = profile_state()
  if profile_key(current) == profile_key(run.profile) then return end
  assert(subset(current.locked, run.profile.locked) and subset(current.tags_locked, run.profile.tags_locked))
  assert(#run.events < 12000)
  local n = #run.events + 1
  run.events[n] = {n = n, profile = current}
  run.profile = current
end

local function sync()
  assert(run.game == G.GAME and run.profile_slot == G.SETTINGS.profile)
  sync_profile()
  sync_area("hand", G.hand)
  sync_area("joker", G.jokers)
end

local function targets(c)
  if c then
    local cons = c.ability and c.ability.consumeable
    if c.config.center_key ~= "c_aura" and
       not (type(cons) == "table" and (cons.max_highlighted or 0) > 0) then return 0 end
  end
  local m = 0
  for _, card in ipairs(G.hand.highlighted) do
    local pos = assert(position(G.hand, card))
    assert(pos < 24)
    m = m + 2^pos
  end
  return m
end

local function code_for(name, e)
  if simple[name] then return simple[name] end
  if name == "play_cards_from_highlighted" then return "play " .. targets() end
  if name == "discard_cards_from_highlighted" then return "discard " .. targets() end
  local c = assert(e.config.ref_table)
  if name == "buy_from_shop" then
    local i = assert(position(G.shop_jokers, c))
    if e.config.id == "buy_and_use" then return "buy_use " .. i .. " " .. targets(c) end
    return "buy " .. i
  elseif name == "sell_card" then
    local j = position(G.jokers, c)
    if j then return "sell_joker " .. j end
    return "sell_consumable " .. assert(position(G.consumeables, c))
  end
  local i = position(G.shop_vouchers, c)
  if i then return "redeem " .. i end
  i = position(G.shop_booster, c)
  if i then return "open " .. i end
  i = position(G.pack_cards, c)
  if i then return "pick " .. i .. " " .. targets(c) end
  return "use " .. assert(position(G.consumeables, c)) .. " " .. targets(c)
end

-- Compare the public hand subject independent of its physical permutation.
-- Object identity tracks slots only. Hidden faces and IDs are never read.
local function sort_subject()
  local cards = G.hand and G.hand.cards or {}
  local subject = {count = #cards, faces = {}, hidden = false, modes = {}}
  for _, c in ipairs(cards) do
    if c.facing == "back" then
      subject.faces[c], subject.hidden = "back", true
    elseif c.facing == "front" then
      subject.faces[c] = table.concat({"front", tostring(c.base and c.base.id),
        tostring(c.base and c.base.suit), tostring(c.config and c.config.center_key)}, "|")
    else
      subject.faces[c] = "unknown"
    end
  end
  return subject
end

local function same_sort_subject(a, b)
  if not a or a.count ~= b.count then return false end
  for c, face in pairs(b.faces) do if a.faces[c] ~= face then return false end end
  return true
end

local function note_sort(mode)
  local subject = sort_subject()
  if not same_sort_subject(run.sort_seen, subject) then run.sort_seen = subject end
  run.sort_seen.modes[mode] = true
end

local function observe(name, e)
  sync()
  record(code_for(name, e))
  -- These publicly chosen consumables can invalidate a previously seen sort
  -- even when the same physical card remains face-down. Never inspect it.
  local c = e and e.config and e.config.ref_table
  local key = c and c.config and c.config.center_key
  local changes_order = key == "c_strength" or key == "c_death" or
    key == "c_star" or key == "c_moon" or key == "c_sun" or key == "c_world" or
    key == "c_sigil" or key == "c_ouija" or key == "c_tower"
  if name == "play_cards_from_highlighted" or name == "discard_cards_from_highlighted" or
    changes_order and (name == "use_card" or
     name == "buy_from_shop" and e.config.id == "buy_and_use") then
    run.sort_seen = nil
  end
  if name == "skip_blind" then run.observed_skip = true end
  run.pending_hook, run.pending_buy_use = nil, nil
  local blind = G.GAME.blind
  if name == "play_cards_from_highlighted" and blind and
     blind.name == "The Hook" and not blind.disabled then
    run.pending_hook = blind
  elseif name == "buy_from_shop" and e and e.config and e.config.id == "buy_and_use" then
    local card = e.config.ref_table
    assert(position(G.shop_jokers, card))
    run.pending_buy_use = {event = e, card = card}
  end
  run.hand, run.joker = nil, nil
end

-- Vanilla Tag:apply_to_run schedules these exact free Booster uses and a
-- Boss Tag reroll asynchronously inside the original skip transition. They
-- are not player commands or separate simulator actions. The final replay
-- still has to match every physical and public field exactly.
local tag_pack = {p_arcana_mega_1="tag_charm",p_arcana_mega_2="tag_charm",
  p_celestial_mega_1="tag_meteor",p_celestial_mega_2="tag_meteor",p_spectral_normal_1="tag_ethereal",
  p_standard_mega_1="tag_standard",p_buffoon_mega_1="tag_buffoon"}
local function automatic_tag_callback(name, e)
  if not run.observed_skip then return false end
  local key
  if name == "reroll_boss" and G.from_boss_tag == true and e == nil then
    key = "tag_boss"
  elseif name == "use_card" then
    local c = e and e.config and e.config.ref_table
    if not (c and c.from_tag == true and c.cost == 0 and c.ability and
      c.ability.set == "Booster" and c.config and not position(G.shop_booster,c) and
      not position(G.pack_cards,c) and not position(G.consumeables,c)) then return false end
    key = tag_pack[c.config.center_key]
  end
  if not key then return false end
  -- A real tag remains in G.GAME.tags, marked triggered, until its scheduled
  -- callback finishes. Object identity disambiguates a Double Tag duplicate.
  for _, tag in ipairs(G.GAME.tags or {}) do
    if tag.key == key and tag.triggered == true and not run.automatic_tags[tag] then
      run.automatic_tags[tag] = true
      return true
    end
  end
  return false
end

-- Internal vanilla callbacks which settle the original observed action.
-- The Hook passes (nil,true) after an observed play, not a player discard.
-- Buy-and-use passes the identical purchase event/card after leaving shop.
local function automatic_transition_callback(name, e, internal)
  if name == "discard_cards_from_highlighted" and e == nil and internal == true and
     run.pending_hook and run.pending_hook == G.GAME.blind and
     run.pending_hook.name == "The Hook" and not run.pending_hook.disabled then
    run.pending_hook = nil
    return true
  end
  local p = run.pending_buy_use
  if name == "use_card" and internal == true and p and e == p.event and
     e.config and e.config.ref_table == p.card and e.config.id == "buy_and_use" and
     not position(G.shop_jokers, p.card) then
    run.pending_buy_use = nil
    return true
  end
  return automatic_tag_callback(name, e)
end

local function hook(name)
  local original = G.FUNCS[name]
  if original == hooks[name] then return end
  if type(original) ~= "function" then
    if hooks[name] then invalidate("hook changed: " .. name) end
    return
  end
  if hooks[name] then invalidate("hook changed: " .. name) end
  hooks[name] = function(...)
    if not run or run.inside then return original(...) end
    if automatic_transition_callback(name, ...) then return original(...) end
    local before = run
    if not pcall(observe, name, ...) then invalidate("action observation refused: " .. name) end
    before.inside = true
    local function finish(...)
      before.inside = false
      if select(1, ...) == false then
        invalidate("game action refused: " .. name)
      elseif run == before and (name == "sort_hand_suit" or name == "sort_hand_value") then
        local mode = name == "sort_hand_suit" and "suit desc" or "desc"
        if G.hand and G.hand.config and G.hand.config.sort == mode then
          if not pcall(note_sort, mode) then invalidate("sort observation refused") end
        end
      end
      return ...
    end
    return finish(original(...))
  end
  G.FUNCS[name] = hooks[name]
end

function B.install_evidence()
  if not (G and G.FUNCS and Game and type(Game.start_run) == "function") then return end
  if Game.start_run ~= start_hook then
    invalidate("start hook changed")
    local original = Game.start_run
    start_hook = function(self, args, ...)
      invalidate(args and args.savetext and "resumed save: waiting for checkpoint" or "no witnessed run")
      resume_pending = nil
      local function finish(...)
        if self == G and G.GAME and not (args and (args.savetext or args.challenge)) then
          local ok, profile = pcall(profile_state)
          if ok then run = {game = G.GAME, profile_slot = G.SETTINGS.profile,
            initial_profile = profile, profile = profile, events = {__array = true},
            automatic_tags = {}, last_matched_command_prefix = 0}
            invalid_prefix, invalid_matched_prefix = nil, nil
          end
        elseif self == G and G.GAME and args and args.savetext and not args.challenge then
          -- The real game may replay a saved ACTION asynchronously. Only
          -- attempt attachment once the resumed decision has settled.
          resume_pending = G.GAME
        end
        return ...
      end
      return finish(original(self, args, ...))
    end
    Game.start_run = start_hook
    if B.accept_boundary then B.accept_boundary(Game, "start_run", original, start_hook) end
  end
  for name in pairs(simple) do hook(name) end
  for _, name in ipairs({"play_cards_from_highlighted", "discard_cards_from_highlighted",
                         "use_card", "sell_card", "buy_from_shop"}) do hook(name) end
end

function B.order_evidence(kind)
  if not run then return end
  if not pcall(function()
    local n = #run.events
    sync()
    -- As in the simulator, a Joker move already sets its gate. Only
    -- an identity permutation needs an extra marker.
    if kind == "reorder_jokers" then
      for i = n + 1, #run.events do
        if type(run.events[i].code) == "string" and run.events[i].code:match("^move_joker ") then return end
      end
    end
    record(kind)
  end) then invalidate("order observation refused") end
end

local function witness_origin_and_art()
  if not run.initial_sort_id then
    assert(#run.events == 0 and G.STATE == G.STATES.BLIND_SELECT and
      G.GAME.round == 0 and G.GAME.round_resets.ante == 1)
    assert(type(G.sort_id) == "number" and G.sort_id >= 0 and G.sort_id == math.floor(G.sort_id))
    run.initial_sort_id = G.sort_id
  end
  if not run.first_buffoon_seen and G.STATE == G.STATES.SHOP and
     G.GAME.round == 1 and G.GAME.round_resets.ante == 1 and G.GAME.first_shop_buffoon then
    for _, c in ipairs(G.shop_booster and G.shop_booster.cards or {}) do
      if c.ability and c.ability.booster_pos == 1 then
        local k = c.config.center_key
        if k == "p_buffoon_normal_1" or k == "p_buffoon_normal_2" then
          run.first_buffoon_seen = true
          if k == "p_buffoon_normal_2" then
            assert(type(c.sort_id) == "number" and c.sort_id > 0 and c.sort_id == math.floor(c.sort_id))
            run.first_buffoon_art = {sort_id = c.sort_id, slot = 1, variant = k}
          end
        end
        break
      end
    end
  end
end

-- Sidecar-only recovery. Two atomic alternating records hold one witnessed
-- event list and up to 24 exact settled prefix identities. Unknown snapshots
-- never replace a checkpoint. The client must still replay and compare every
-- field before acting on a recovered provisional journal.
local CHECKPOINT_SLOTS = {"barlo_public_run_checkpoint_a.json", "barlo_public_run_checkpoint_b.json"}
local CHECKPOINT_MAX = 24
local CHECKPOINT_BYTES = 8 * 1024 * 1024
local function sha256(text)
  return love.data.encode("string", "hex", love.data.hash("sha256", text))
end
local function load_checkpoint(slot)
  local raw = love.filesystem.read(slot)
  if type(raw) ~= "string" or #raw > CHECKPOINT_BYTES then return nil end
  local env = json.decode(raw)
  if type(env) ~= "table" or env.version ~= 1 or type(env.generation) ~= "number" or
     env.generation < 1 or env.generation ~= math.floor(env.generation) or
     type(env.payload) ~= "string" or type(env.sha256) ~= "string" or
     sha256(env.payload) ~= env.sha256 then return nil end
  local p = json.decode(env.payload)
  if type(p) ~= "table" or p.version ~= 1 or type(p.identity) ~= "table" or
     type(p.events) ~= "table" or #p.events > 12000 or type(p.checkpoints) ~= "table" or
     #p.checkpoints < 1 or #p.checkpoints > CHECKPOINT_MAX then return nil end
  return {generation = env.generation, payload = p, slot = slot}
end
local function load_checkpoints()
  local records = {}
  for _, slot in ipairs(CHECKPOINT_SLOTS) do
    local ok, x = pcall(load_checkpoint, slot)
    if ok and x then records[#records+1] = x end
  end
  table.sort(records, function(a,b) return a.generation > b.generation end)
  if records[1] then checkpoint_generation = math.max(checkpoint_generation, records[1].generation) end
  return records
end
local function same(a,b) return json.encode(a) == json.encode(b) end
local function prefix_of(a,b)
  if #a > #b then return false end
  for i = 1, #a do if not same(a[i],b[i]) then return false end end
  return true
end
local function identity_from_game()
  local game = G.GAME
  return {seed = game.pseudorandom and game.pseudorandom.seed,
    back = game.selected_back_key and game.selected_back_key.key,
    stake = game.stake, profile_slot = tostring(G.SETTINGS.profile)}
end
local function atomic_checkpoint(payload)
  -- Check which slot is *actually valid* now; a corrupted newest slot
  -- must not cause us to overwrite the sole surviving older checkpoint.
  local valid = load_checkpoints()
  local next_generation = checkpoint_generation + 1
  local slot = valid[1] and (valid[1].slot == CHECKPOINT_SLOTS[1] and CHECKPOINT_SLOTS[2] or CHECKPOINT_SLOTS[1]) or CHECKPOINT_SLOTS[2]
  local tmp = slot .. ".tmp"
  local text = json.encode(payload)
  local bytes = json.encode({version = 1,generation = next_generation,payload = text,sha256 = sha256(text)})
  assert(#bytes <= CHECKPOINT_BYTES)
  assert(love.filesystem.write(tmp,bytes))
  assert(love.filesystem.read(tmp) == bytes)
  -- Replace only the older slot; the other good slot survives any interruption.
  love.filesystem.remove(slot)
  local dir = love.filesystem.getSaveDirectory()
  local ok, err = os.rename(dir .. "/" .. tmp, dir .. "/" .. slot)
  if not ok then love.filesystem.remove(tmp); error("checkpoint rename failed: " .. tostring(err)) end
  checkpoint_generation = next_generation
end
local function checkpoint_info(c)
  if not c then return nil end
  return {count = c.count, seq = c.seq, state = c.state, ante = c.ante, round = c.round}
end
function B.persist_checkpoint(payload)
  if not (payload and payload.state and payload.state.az and payload.state.az.settled and not payload.screen) then return end
  local journal = payload.state.az.public_run
  if not (journal and journal.known and journal.version == 2 and run) then
    -- Diagnosis is never accepted as a checkpoint or used to infer.
    if journal and journal.reason then
      local text = json.encode({version = 1,reason = journal.reason,
        observed_event_prefix = journal.observed_event_prefix,last_matched_command_prefix = journal.last_matched_command_prefix,
        last_checkpoint = last_valid_checkpoint or json.null,seq = payload.seq})
      if #text <= CHECKPOINT_BYTES then love.filesystem.write("barlo_public_run_refusal.json",text) end
    end
    return
  end
  if not checkpoint_store then
    local records = load_checkpoints()
    checkpoint_store = records[1] and records[1].payload or nil
  end
  local id = identity_from_game()
  assert(type(id.seed) == "string" and type(id.back) == "string" and type(id.stake) == "number")
  local c = {count = journal.count,seq = payload.seq,mod_sig = payload.mod_sig,
    sort_id = payload.state.sort_id,state = payload.state.state,ante = payload.state.ante,round = payload.state.round,
    current_profile = run.profile,first_buffoon_art = journal.first_buffoon_art,
    first_buffoon_seen = run.first_buffoon_seen == true,last_matched_command_prefix = run.last_matched_command_prefix or 0}
  local p = checkpoint_store
  if not (p and same(p.identity,id) and same(p.initial_profile,journal.initial_profile) and
          p.initial_sort_id == journal.initial_sort_id and
          (prefix_of(p.events,journal.events) or prefix_of(journal.events,p.events))) then
    p = {version = 1,identity = id,initial_profile = journal.initial_profile,
      initial_sort_id = journal.initial_sort_id,events = {__array=true},checkpoints = {__array=true}}
  end
  local ring = {__array=true}
  for _, old in ipairs(p.checkpoints) do if old.count <= c.count then ring[#ring+1] = old end end
  if #ring > 0 and same(ring[#ring],c) then last_valid_checkpoint = checkpoint_info(c); return end
  ring[#ring+1] = c
  while #ring > CHECKPOINT_MAX do table.remove(ring,1) end
  local next = {version = 1,identity = id,initial_profile = journal.initial_profile,
    initial_sort_id = journal.initial_sort_id,events = journal.events,checkpoints = ring}
  atomic_checkpoint(next)
  checkpoint_store = next
  last_valid_checkpoint = checkpoint_info(c)
end
local function recover_checkpoint()
  if resume_pending ~= G.GAME or not B.is_settled() then return false end
  resume_pending = nil
  local records = load_checkpoints()
  local id, cur = identity_from_game(), profile_state()
  if records[1] then
    local latest = records[1].payload.checkpoints
    last_valid_checkpoint = checkpoint_info(latest[#latest])
  end
  for _, record in ipairs(records) do
    local p = record.payload
    if same(p.identity,id) then
      for i = #p.checkpoints,1,-1 do
        local c = p.checkpoints[i]
        if c.state == B.vanilla_state_name() and c.sort_id == G.sort_id and
           c.ante == G.GAME.round_resets.ante and c.round == G.GAME.round and
           same(c.current_profile,cur) and type(c.count) == "number" and c.count >= 0 and c.count <= #p.events and c.count == math.floor(c.count) then
          local events = {__array=true}
          local skipped = false
          for n=1,c.count do events[n] = p.events[n]; if events[n].code == "skip" then skipped = true end end
          local candidate = {game = G.GAME,profile_slot = G.SETTINGS.profile,initial_profile = p.initial_profile,
            profile = cur,events = events,initial_sort_id = p.initial_sort_id,
            first_buffoon_art = c.first_buffoon_art ~= json.null and c.first_buffoon_art or nil,
            first_buffoon_seen = c.first_buffoon_seen == true,observed_skip = skipped,
            automatic_tags = {},last_matched_command_prefix = c.last_matched_command_prefix or 0}
          run = candidate
          if B.state_signature() == c.mod_sig then
            -- Rebind physical Lua references only once the resumed public
            -- decision identity matches; client independently verifies replay.
            sync_area("hand",G.hand);sync_area("joker",G.jokers)
            checkpoint_store = p
            last_valid_checkpoint = checkpoint_info(c)
            return true
          end
          run = nil
        end
      end
    end
  end
  invalidate("checkpoint missing or incompatible saved state/allocator")
  return false
end

function B.evidence()
  if not run and resume_pending and B.is_settled() then
    local ok = pcall(recover_checkpoint)
    if not ok then resume_pending = nil; invalidate("checkpoint corrupt or recovery unsupported") end
  end
  if run then
    if run.inside then invalidate("mid-action evidence requested")
    elseif not pcall(witness_origin_and_art) then invalidate("origin/art witness refused")
    elseif not pcall(sync) then invalidate("profile/physical synchronization refused") end
  end
  if not run then return {version = 2, known = false, reason = invalid_reason,
    observed_event_prefix = invalid_prefix or json.null,
    last_matched_command_prefix = invalid_matched_prefix or json.null,
    last_valid_checkpoint = last_valid_checkpoint or json.null} end
  return {version = 2, known = true, count = #run.events, events = run.events,
    initial_profile = run.initial_profile, initial_sort_id = run.initial_sort_id,
    first_buffoon_art = run.first_buffoon_art or json.null}
end

-- Public sorting evidence is a reversible observation, not an actor order.
-- The two vanilla button callbacks are witnessed by the existing journal.
-- Internal object references establish the restoration permutation only; no
-- hidden face, sort_id, hidden rank or suit is read to choose it.
function B.acquire_sort_evidence(allowed)
  if not allowed or not B.is_settled() or not B.quiet_now() then return false end
  if not (G and G.hand and G.hand.cards and G.hand.highlighted and G.hand.config and G.FUNCS) then
    return false
  end
  if G.STATE ~= G.STATES.SELECTING_HAND and not B.is_pack_state(G.STATE) then return false end
  local hand = G.hand
  local mode = hand.config.sort
  local rank, suit = G.FUNCS.sort_hand_value, G.FUNCS.sort_hand_suit
  if (mode ~= "desc" and mode ~= "suit desc") or type(rank) ~= "function" or
     type(suit) ~= "function" or rank ~= hooks.sort_hand_value or suit ~= hooks.sort_hand_suit then
    return false
  end
  local cards, subject = {unpack(hand.cards)}, sort_subject()
  if not subject.hidden then
    if run then run.sort_seen = nil end
    return false
  end
  if not B.evidence().known then return false end
  local previous = run.sort_seen
  if same_sort_subject(previous, subject) and previous.modes.desc and previous.modes["suit desc"] then
    return false
  end
  local highlighted, flags = {unpack(hand.highlighted)}, {}
  local highlight_list = hand.highlighted
  for _, c in ipairs(cards) do flags[c] = c.highlighted end
  -- Set the original physical order even if a callback refuses/errors. A
  -- failure can invalidate evidence, but must never leave the hand rearranged.
  local function restore()
    assert(G.hand == hand and #hand.cards == #cards)
    for i, card in ipairs(cards) do
      local j = i
      while j <= #cards and hand.cards[j] ~= card do j = j + 1 end
      assert(j <= #cards)
      if j ~= i then table.insert(hand.cards, i, table.remove(hand.cards, j)) end
    end
    hand.config.sort = mode
    if hand.set_ranks then hand:set_ranks() end
    hand.highlighted = highlight_list
    for i = #highlight_list, 1, -1 do highlight_list[i] = nil end
    for i, c in ipairs(highlighted) do highlight_list[i] = c end
    for _, c in ipairs(cards) do
      if c.highlighted ~= flags[c] then
        if type(c.highlight) == "function" then c:highlight(flags[c] == true) end
        c.highlighted = flags[c]
      end
    end
  end
  local old_run = run
  local ok = pcall(function()
    -- This synchronizes any preceding ordinary drags before the first sort.
    sync()
    local first, last = suit, rank
    local other_mode = "suit desc"
    if mode == "suit desc" then first, last, other_mode = rank, suit, "desc" end
    assert(first() ~= false and run == old_run and hand.config.sort == other_mode)
    assert(last() ~= false and run == old_run and hand.config.sort == mode)
    -- Snapshot the final sorted order BEFORE restoring so that the ordinary
    -- move_hand events are meaningful (and do not consume actor reorder gates).
    sync()
  end)
  local restored = pcall(restore)
  if not ok or not restored or run ~= old_run or not pcall(sync) then
    invalidate("automatic sort evidence refused")
    return false
  end
  return true
end

-- Diagnostic only: this prefix was attached to a command whose bridge
-- signature matched; it is not an independent proof and never authorizes
-- replay when known=false.
function B.mark_command_prefix()
  if run then run.last_matched_command_prefix = #run.events end
end

function B.state_table()
  local ep = B.rearrange_epoch_key()
  if B.rearrange_epoch ~= nil and B.rearrange_epoch ~= ep then B.rearranges = 0 end
  B.rearrange_epoch = ep
  local g = G.GAME
  local s = {
    frame = B.frame,
    state = B.vanilla_state_name(),
    ante = g.round_resets.ante,
    round = g.round,
    dollars = g.dollars,
    chips = g.chips,
    hands_left = g.current_round.hands_left,
    discards_left = g.current_round.discards_left,
    reroll_cost = g.current_round.reroll_cost,
    blind = g.blind and {name = g.blind.name, chips = g.blind.chips, disabled = g.blind.disabled, dollars = g.blind.dollars} or nil,
    blind_on_deck = g.blind_on_deck,
    blind_states = g.round_resets.blind_states,
    blind_choices = g.round_resets.blind_choices,
    blind_tags = g.round_resets.blind_tags,
    voucher = B.vanilla_voucher(g.current_round.voucher),
    hand = area_info(G.hand),
    deck = area_info(G.deck),
    discard = area_info(G.discard),
    jokers = area_info(G.jokers),
    consumables = area_info(G.consumeables),
    shop_jokers = area_info(G.shop_jokers),
    shop_vouchers = area_info(G.shop_vouchers),
    shop_booster = area_info(G.shop_booster),
    pack_cards = G.pack_cards and area_info(G.pack_cards) or nil,
    pack_choices = g.pack_choices,
    joker_limit = G.jokers and G.jokers.config.card_limit,
    consumable_limit = G.consumeables and G.consumeables.config.card_limit,
    hand_limit = G.hand and G.hand.config.card_limit,
    hands = {},
    rng = {},
    won = g.won,
    skips = g.skips,
    free_rerolls = g.current_round.free_rerolls,
    rr_hands = g.round_resets.hands,
    rr_discards = g.round_resets.discards,
    rr_reroll_cost = g.round_resets.reroll_cost,
    interest_cap = g.interest_cap,
    interest_amount = g.interest_amount,
    discount_percent = g.discount_percent,
    bankrupt_at = g.bankrupt_at,
    probabilities = g.probabilities.normal,
    shop_joker_max = g.shop.joker_max,
    tarot_rate = g.tarot_rate, planet_rate = g.planet_rate, edition_rate = g.edition_rate,
    playing_card_rate = g.playing_card_rate, spectral_rate = g.spectral_rate,
    last_hand_played = g.last_hand_played,
    last_tarot_planet = g.last_tarot_planet,
    most_played = g.current_round.most_played_poker_hand,
    round_dollars = g.current_round.dollars,
    idol = {rank = g.current_round.idol_card.id, suit = g.current_round.idol_card.suit},
    mail = g.current_round.mail_card.id,
    ancient = g.current_round.ancient_card.suit,
    castle = g.current_round.castle_card.suit,
    hands_played = g.hands_played,
    hands_played_round = g.current_round.hands_played,
    discards_used = g.current_round.discards_used,
    unused_discards = g.unused_discards,
    ecto_minus = g.ecto_minus,
    gros_michel_extinct = g.pool_flags.gros_michel_extinct or false,
    boss_rerolled = g.round_resets.boss_rerolled,
    starting_deck_size = g.starting_deck_size,
    sort_mode = G.hand and G.hand.config.sort,
    pack_size = B.pack_size or g.pack_size, -- vanilla value (SMODS leaves pack_size alone)
  }
  local function keys_of(t)
    local out = {__array = true}
    for k, v in pairs(t or {}) do if v then out[#out+1] = k end end
    table.sort(out)
    return out
  end
  -- Vanilla (name-based) used_jokers in a bridge session (see core.lua),
  -- else the game's own; SMODS's key-based set also goes to az.
  s.used_jokers = keys_of(g.used_jokers)
  local uv = {__array = true}
  for k, v in pairs(g.used_vouchers) do if v then uv[#uv+1] = k end end
  table.sort(uv)
  s.used_vouchers = uv
  s.tag_info = {__array = true}
  for i, t in ipairs(g.tags) do s.tag_info[i] = {key = t.key, triggered = t.triggered, orbital = t.ability and t.ability.orbital_hand or json.null} end
  for k, v in pairs(g.hands) do
    s.hands[k] = {level = v.level, chips = v.chips, mult = v.mult, played = v.played, played_this_round = v.played_this_round, visible = v.visible}
  end
  sim_state(s, g)
  local extra_rng = {}
  for k, v in pairs(g.pseudorandom) do
    if B.smods_only_rng(k) then extra_rng[k] = v else s.rng[k] = v end
  end
  s.az = {
    raw_state = B.state_name(G.STATE),
    booster = nil,
    seed = g.pseudorandom and g.pseudorandom.seed or nil,
    stake = g.stake,
    back = g.selected_back_key and g.selected_back_key.key or nil,
    settled = B.is_settled(),
    paused = G.SETTINGS.paused and true or false,
    smods_used_jokers = keys_of(g.used_jokers),
    smods_rng = extra_rng,
    steamodded = false,
    rearranges = B.rearranges or 0,
    public_run = B.evidence(),
  }
  return s
end

-- Compact signature of the current decision-relevant game state. The client
-- sends the signature it saw back with an action command; the mod refuses to
-- execute if the live game no longer matches it.
function B.state_signature()
  if not (G and G.GAME) then return "" end
  local parts = {}
  local function add(v) parts[#parts + 1] = tostring(v == nil and "" or v) end
  local function area(area)
    for _, c in ipairs(area and area.cards or {}) do
      add(c.sort_id or "")
      add(c.config and c.config.center_key or "")
    end
    add("|")
  end
  add(run and #run.events or "unknown")
  add(B.vanilla_state_name())
  add(B.screen() or "")
  add(G.GAME.won and "won" or "")
  add(G.GAME.round_resets and G.GAME.round_resets.ante or "")
  add(G.GAME.round or "")
  add(G.GAME.dollars or "")
  add(G.GAME.chips or "")
  add(G.GAME.blind and G.GAME.blind.name or "")
  add(G.GAME.current_round and G.GAME.current_round.hands_left or "")
  add(G.GAME.current_round and G.GAME.current_round.discards_left or "")
  add(G.GAME.pack_choices or "")
  area(G.hand)
  area(G.jokers)
  area(G.consumeables)
  area(G.shop_jokers)
  area(G.shop_vouchers)
  area(G.shop_booster)
  area(G.pack_cards)
  return table.concat(parts, ",")
end

function B.state()
  return json.encode(B.state_table())
end

return B
