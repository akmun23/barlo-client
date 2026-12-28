-- Profile/save protection when AI-supported runs do not count.
-- Ported from upstream AnteZero mod/src/{bot,core}.lua (MIT, commit
-- 4475dadcdebca50653143f1a6d8185f82c69ddc3), adapted to vanilla Balatro.
-- Keep run-local mechanics intact: usage functions also update G.GAME (Fool,
-- hand counts, etc.). Isolate the profile rather than suppressing those calls.

local P = { protected = false, saved = nil, hooks = {} }

local function copy_table(v, seen)
  if type(v) ~= 'table' then return v end
  seen = seen or {}
  if seen[v] then return seen[v] end
  local out = {}
  seen[v] = out
  for k, val in pairs(v) do out[copy_table(k, seen)] = copy_table(val, seen) end
  return out
end

local function choices(to, from)
  for _, k in ipairs({ 'MEMORY', 'last_choices' }) do to[k] = copy_table(from[k]) end
  return to
end

local function uda_snapshot()
  local uda = {}
  for _, name in ipairs({ 'P_CENTERS', 'P_BLINDS', 'P_TAGS', 'P_SEALS' }) do
    if type(G[name]) ~= 'table' then return nil end
    for k, v in pairs(G[name]) do
      uda[k] = (v.unlocked and 'u' or '') .. (v.discovered and 'd' or '') .. (v.alerted and 'a' or '')
    end
  end
  return uda
end

local function same_unlocks(s)
  local live = uda_snapshot()
  if not live then return false end
  for k, v in pairs(live) do
    if not s.uda[k] or v:gsub('a', '') ~= s.uda[k]:gsub('a', '') then return false end
  end
  for k in pairs(s.uda) do if live[k] == nil then return false end end
  if type(G.P_LOCKED) ~= 'table' or #G.P_LOCKED ~= #s.locked then return false end
  for i, v in ipairs(s.locked) do if G.P_LOCKED[i] ~= v then return false end end
  return true
end

local function safe_profile(s)
  return choices(copy_table(s.original), s.shadow)
end

function P.outgoing(msg)
  if not P.protected or type(msg) ~= 'table' then return msg end
  local s, t = P.saved, msg.type
  if not s then return nil end
  if t == 'save_run' then
    -- Only a run save queued by the player before protection may still flush.
    if s.queued_run and msg.save_table == s.queued_run and msg.profile_num == s.slot then return msg end
    return nil
  end
  if t == 'save_settings' then
    if msg.profile_num ~= s.slot or type(msg.save_settings) ~= 'table'
      or msg.save_settings.profile ~= s.slot then return nil end
    return { type = t, save_settings = msg.save_settings, profile_num = s.slot, save_profile = safe_profile(s) }
  end
  if t == 'save_progress' then
    local p = msg.save_progress
    if type(p) ~= 'table' or type(p.SETTINGS) ~= 'table' or p.SETTINGS.profile ~= s.slot then return nil end
    return { type = t, save_progress = { UDA = copy_table(s.uda), SETTINGS = p.SETTINGS, PROFILE = safe_profile(s) } }
  end
  -- Metrics, notifications and unknown save requests may encode protected progress.
  return nil
end

local function channel_hook()
  local manager = G and G.SAVE_MANAGER
  if type(manager) ~= 'table' then return false end
  local real = manager.channel
  if P._proxy and real == P._proxy then return true end
  if P.protected then return false end
  -- LÖVE Channel is userdata; tests and some wrappers use a table. Only require
  -- the actual native push method, and forward all other methods on the real receiver.
  if type(real) ~= 'table' and type(real) ~= 'userdata' then return false end
  local ok, push = pcall(function() return real.push end)
  if not ok or type(push) ~= 'function' then return false end
  local function filtered(method, msg, ...)
    if P.protected and type(msg) == 'table' and type(msg.type) == 'string' and msg.type:sub(1, 5) == 'save_' then
      msg = P.outgoing(msg)
      if not msg then return true end
    end
    return real[method](real, msg, ...)
  end
  local proxy = setmetatable({ push = function(_, ...) return filtered('push', ...) end }, {
    __index = function(_, k)
      local v = real[k]
      if type(v) == 'function' then
        if k == 'supply' then return function(_, ...) return filtered(k, ...) end end
        return function(_, ...) return v(real, ...) end
      end
      return v
    end,
  })
  manager.channel = proxy
  if manager.channel ~= proxy then return false end
  P._proxy = proxy
  return true
end

local function hook(owner, name, wrap)
  if type(owner) ~= 'table' or type(owner[name]) ~= 'function' then return false end
  local installed = P.hooks[owner]
  if not installed then installed = {}; P.hooks[owner] = installed end
  if installed[name] then return owner[name] == installed[name] end
  local wrapper = wrap(owner[name])
  owner[name] = wrapper
  installed[name] = wrapper
  return owner[name] == wrapper
end

-- The state journal deliberately wraps this same start boundary. Only its
-- explicitly attested outer wrapper may extend the already installed chain.
function P.accept_boundary(owner, name, inner, outer)
  local installed = P.hooks[owner]
  if owner ~= Game or name ~= 'start_run' or not installed or installed[name] ~= inner
    or type(outer) ~= 'function' or owner[name] ~= outer then return false end
  installed[name] = outer
  return true
end

local function blocked(orig)
  return function(...)
    if P.protected then return end
    return orig(...)
  end
end

local function boundary(orig)
  return function(...)
    P.release()
    return orig(...)
  end
end

function P.install_hooks()
  if type(G) ~= 'table' or not channel_hook() then return false, 'save channel unavailable' end
  -- The installed vanilla game mutates card definitions and P_LOCKED here,
  -- not only in notification callbacks. Stop these at the source, preserving
  -- the exact unlocked pool used by the ongoing run and the client's journal.
  for _, name in ipairs({ 'check_for_unlock', 'unlock_card', 'discover_card', 'inc_steam_stat',
    'unlock_achievement', 'unlock_notify', 'remove_save', 'notify_alert', 'send_score',
    'set_joker_win', 'set_deck_win', 'set_challenge_unlock', 'set_profile_progress', 'set_discover_tallies' }) do
    if not hook(_G, name, blocked) then return false, 'profile hook unavailable: ' .. name end
  end
  -- Release only at the actual game boundary, not the earlier UI event or R
  -- key callback: old-run events can still execute before the boundary.
  for _, name in ipairs({ 'start_run', 'main_menu' }) do
    if not hook(Game, name, boundary) then return false, 'run boundary unavailable: ' .. name end
  end
  if not hook(Game, 'load_profile', blocked) then return false, 'profile switching hook unavailable' end
  for _, name in ipairs({ 'unlock_all', 'load_profile', 'delete_profile', 'profile_select' }) do
    if not hook(G.FUNCS, name, blocked) then return false, 'profile UI hook unavailable: ' .. name end
  end
  return true
end

function P.ready()
  if not (G and G.GAME and G.SETTINGS and G.PROFILES and type(G.ARGS) == 'table'
    and type(G.FILE_HANDLER) == 'table' and type(G.P_LOCKED) == 'table' and type(G.PROFILES[G.SETTINGS.profile]) == 'table') then
    return false, 'active profile unavailable'
  end
  -- The vanilla competition score is stored outside the profile; do not make
  -- an unsupported claim of non-progression for this special mode.
  if G.SETTINGS.COMP then return false, 'competitive profile cannot be protected' end
  local ok, installed, why = pcall(P.install_hooks)
  if not ok or not installed then return false, ok and why or 'profile hook installation failed' end
  if P.protected then
    local s = P.saved
    if not s or G.PROFILES ~= s.profiles or G.SETTINGS.profile ~= s.slot or G.PROFILES[s.slot] ~= s.shadow
      or G.F_NO_SAVING ~= true or G.F_NO_ACHIEVEMENTS ~= true or not same_unlocks(s) then
      return false, 'profile protection changed during run'
    end
  elseif not uda_snapshot() then return false, 'profile centre tables unavailable' end
  return true
end

function P.ensure(ai_runs_count)
  -- The choice is sticky for this run once protected. Opt-in is untouched for
  -- a new, unprotected run, even on an unsupported game/mod installation.
  if ai_runs_count and not P.protected then return true end
  local ok, why = P.ready()
  if not ok then return false, why end
  if P.protected then return true end
  local original = G.PROFILES[G.SETTINGS.profile]
  local s = { profiles = G.PROFILES, slot = G.SETTINGS.profile, original = original,
    shadow = copy_table(original), uda = uda_snapshot(), locked = { unpack(G.P_LOCKED) }, no_saving = G.F_NO_SAVING, no_achievements = G.F_NO_ACHIEVEMENTS,
    queued_run = G.FILE_HANDLER.run and G.ARGS.save_run or nil }
  P.saved = s
  G.PROFILES[s.slot] = s.shadow
  G.F_NO_SAVING = true
  G.F_NO_ACHIEVEMENTS = true
  P.protected = true
  return true
end

function P.release()
  if not P.protected then return end
  local s = P.saved
  local intact = s and G and G.PROFILES == s.profiles and G.PROFILES[s.slot] == s.shadow
  if intact then
    -- Only restore our own shadow reference. Do not copy old unlock flags,
    -- overwrite the whole live profile, change G.GAME.won, or write a save.
    choices(s.original, s.shadow)
    G.PROFILES[s.slot] = s.original
    -- A progress request may still refer to the shadow after release. Replace
    -- that pending payload's profile/UDA before the native update flushes it.
    if G.FILE_HANDLER and G.FILE_HANDLER.progress and G.ARGS and type(G.ARGS.save_progress) == 'table' then
      local pending = G.ARGS.save_progress
      if type(pending.SETTINGS) == 'table' and pending.SETTINGS.profile == s.slot then
        pending.PROFILE, pending.UDA = s.original, copy_table(s.uda)
      end
    end
  end
  if s and G then
    -- Never let an unsupported, shadow-bearing deferred write escape after
    -- a profile slot was externally replaced. Do not repair that other slot.
    if not intact and G.FILE_HANDLER and G.FILE_HANDLER.progress and G.ARGS and type(G.ARGS.save_progress) == 'table'
      and G.ARGS.save_progress.PROFILE == s.shadow then G.FILE_HANDLER.progress = nil end
    if G.FILE_HANDLER and G.FILE_HANDLER.run and G.ARGS and G.ARGS.save_run ~= s.queued_run then G.FILE_HANDLER.run = nil end
    if G.FILE_HANDLER and G.FILE_HANDLER.metrics then G.FILE_HANDLER.metrics = nil end
    if G.F_NO_SAVING == true then G.F_NO_SAVING = s.no_saving end
    if G.F_NO_ACHIEVEMENTS == true then G.F_NO_ACHIEVEMENTS = s.no_achievements end
  end
  P.saved, P.protected = nil, false
end

-- Kept until the command bridge's P.ensure migration lands; old callers
-- ignore the return value, while P.ensure is the fail-closed action gate.
P.protect = P.ensure

return P
