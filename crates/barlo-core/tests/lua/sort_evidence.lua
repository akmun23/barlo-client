-- Real bridge journal with vanilla callbacks mocked; no hidden faces/IDs
-- are available to the evidence collector.
package.preload['barlo_client_json'] = function() return dofile('mod/barlo-client/src/json.lua') end
local B = dofile('mod/barlo-client/src/state.lua')
local function front()
  return {facing = 'front', base = {id = 2, suit = 'Spades'}, config = {center_key='c_base'}, highlighted=false}
end
local function back()
  return setmetatable({facing='back', highlighted=false}, {
    __index = function(_, k)
      if k == 'base' or k == 'sort_id' or k == 'config' then error('hidden identity read: ' .. k) end
    end
  })
end
local a, b, c, d = front(), back(), front(), back()
local ranks, suits
local sort_calls = {}
local function sorted(order, mode)
  table.insert(sort_calls, mode)
  G.hand.cards = {unpack(order)}
  G.hand.config.sort = mode
  -- Mock a sort implementation that clears highlights; restore them too.
  for _, card in ipairs(G.hand.highlighted) do card.highlighted = false end
  G.hand.highlighted = {}
end
local function hand()
  return {cards={}, highlighted={}, config={sort='desc'}, set_ranks=function() end}
end
G = {
  GAME = {round = 0, round_resets={ante=1}, current_round={hands_left=4,discards_left=3}},
  SETTINGS = {profile='1',paused=false}, sort_id=99,
  STATE = 2, STATES={SELECTING_HAND=1,BLIND_SELECT=2,SHOP=3,ROUND_EVAL=4,GAME_OVER=5,
    TAROT_PACK=6,PLANET_PACK=7,SPECTRAL_PACK=8,STANDARD_PACK=9,BUFFOON_PACK=10},
  STATE_COMPLETE = true, blind_select={}, buttons={},
  P_CENTERS={}, P_TAGS={}, hand=hand(), jokers={cards={}},
  E_MANAGER={queues={base={}}},CONTROLLER={locks={}},FUNCS={},
}
Game = {start_run = function() end}
G.FUNCS.select_blind = function()
  G.STATE = G.STATES.SELECTING_HAND
  G.GAME.round = 1
  G.hand.cards = {c,a,b}
  G.hand.highlighted = {c,b}
  c.highlighted,b.highlighted = true,true
  ranks, suits = {a,b,c}, {b,c,a}
end
local fail_rank = false
G.FUNCS.sort_hand_value = function()
  sorted(ranks, 'desc')
  if fail_rank then return false end
end
G.FUNCS.sort_hand_suit = function() sorted(suits, 'suit desc') end
G.FUNCS.play_cards_from_highlighted = function()
  G.hand.cards = {d,a,c}
  G.hand.highlighted = {}
  c.highlighted,b.highlighted = false,false
  ranks,suits = {a,c,d},{d,c,a}
end
local function events(expected)
  local e = B.evidence()
  assert(e.known, tostring(e.reason))
  assert(e.count == #expected, tostring(e.count) .. ' ~= ' .. #expected)
  for i, code in ipairs(expected) do
    assert(e.events[i].n == i and e.events[i].code == code,
      tostring(e.events[i].code) .. ' ~= ' .. code)
  end
end
B.install_evidence()
B.quiet = 3
assert(not B.acquire_sort_evidence(true), 'unwitnessed run must not touch the hand')
Game.start_run(G,{})
events({})
G.FUNCS.select_blind()
events({'select'})
local epoch, rearranges = B.rearrange_epoch, B.rearranges
assert(not B.acquire_sort_evidence(false), 'Play permission is mandatory')
B.quiet = 2
assert(not B.acquire_sort_evidence(true), 'must be settled')
B.quiet = 3
G.CONTROLLER.locks.test = true
assert(not B.acquire_sort_evidence(true), 'must be quiet now')
G.CONTROLLER.locks.test = nil
assert(#sort_calls == 0)
assert(B.acquire_sort_evidence(true))
assert(sort_calls[1] == 'suit desc' and sort_calls[2] == 'desc')
assert(G.hand.cards[1]==c and G.hand.cards[2]==a and G.hand.cards[3]==b)
assert(G.hand.highlighted[1]==c and G.hand.highlighted[2]==b and c.highlighted and b.highlighted)
assert(G.hand.config.sort == 'desc')
assert(G.GAME.current_round.hands_left == 4 and G.GAME.current_round.discards_left == 3)
assert(B.rearrange_epoch == epoch and B.rearranges == rearranges)
events({'select','sort 1','sort 0','move_hand 2 0'})
assert(not B.acquire_sort_evidence(true))
assert(#sort_calls == 2)
-- A pure physical drag is not new sorting information.
G.hand.cards = {a,c,b}
assert(not B.acquire_sort_evidence(true))
events({'select','sort 1','sort 0','move_hand 2 0','move_hand 1 0'})
-- Play draws a changed hidden hand, initially in suit mode.
G.FUNCS.play_cards_from_highlighted()
G.hand.config.sort = 'suit desc'
assert(B.acquire_sort_evidence(true))
assert(sort_calls[3] == 'desc' and sort_calls[4] == 'suit desc')
assert(G.hand.config.sort == 'suit desc')
assert(G.hand.cards[1]==d and G.hand.cards[2]==a and G.hand.cards[3]==c)
assert(#G.hand.highlighted == 0)
events({'select','sort 1','sort 0','move_hand 2 0','move_hand 1 0','play 6',
  'sort 0','sort 1','move_hand 2 1'})
assert(not B.acquire_sort_evidence(true))
-- A face-up hand has no evidence to acquire.
d.facing = 'front'
d.base = {id=4,suit='Hearts'}
d.config = {center_key='c_base'}
assert(not B.acquire_sort_evidence(true))
assert(#sort_calls == 4)
-- If the player manually witnessed both modes, there is no new evidence.
d.facing, d.base, d.config = 'back', nil, nil
G.FUNCS.play_cards_from_highlighted()
G.FUNCS.sort_hand_value()
G.FUNCS.sort_hand_suit()
assert(#sort_calls == 6 and not B.acquire_sort_evidence(true))
assert(#sort_calls == 6)
-- A failed second sort must restore the physical hand and invalidate the
-- replay rather than publish an unobserved, partially restored history.
G.FUNCS.play_cards_from_highlighted()
G.hand.config.sort = 'desc'
G.hand.highlighted = {d}
d.highlighted = true
fail_rank = true
assert(not B.acquire_sort_evidence(true))
assert(G.hand.cards[1] == d and G.hand.cards[2] == a and G.hand.cards[3] == c)
assert(G.hand.config.sort == 'desc' and G.hand.highlighted[1] == d and d.highlighted)
assert(not B.evidence().known)
print('sort evidence journal ok')
