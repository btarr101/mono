import type { PublicPlayerState, StackObjectView, TargetView } from '../api/types'
import { CardArt } from './CardArt'
import { EmptyZone } from './EmptyZone'
import { GameSheet } from './GameSheet'
import { ProseText } from './ProseText'

interface StackModalProps {
  onClose: () => void
  stack: StackObjectView[]
  players: PublicPlayerState[]
}

const targetName = (target: TargetView, players: PublicPlayerState[]) => {
  if (target.kind === 'player') {
    return players.find(player => player.seat === target.seat)?.player_name ?? target.name
  }
  return target.name
}

export const StackModal = ({ onClose, stack, players }: StackModalProps) => {
  const ordered = stack.slice().reverse()
  return (
    <GameSheet
      opened
      headerExtra={
        <button className="btn stack-hide" type="button" onClick={onClose}>
          Hide
        </button>
      }
      title="Stack"
      onClose={onClose}
    >
      {ordered.length === 0 && <EmptyZone text="The stack is empty." />}
      <div className="stack-list">
        {ordered.map((item, index) => {
          const controller =
            players.find(player => player.seat === item.controller)?.player_name ??
            `Seat ${item.controller}`
          return (
            <div className="stack-item" key={item.object_id}>
              <div className="stack-art" style={{ position: 'relative' }}>
                <CardArt name={item.name} />
              </div>
              <span>
                <b>
                  {item.name}
                  <span className={`stack-kind ${item.is_ability ? 'ability' : ''}`}>
                    {item.is_ability ? 'Ability' : 'Spell'}
                  </span>
                  {index === 0 && <span className="stack-kind ability">Top of stack</span>}
                </b>
                {item.ability_text && (
                  <p className="stack-ability-text">
                    <ProseText players={players} text={item.ability_text} />
                  </p>
                )}
                <em>
                  <ProseText players={players} text={controller} />
                  {item.targets.length > 0 && (
                    <>
                      {' → targets: '}
                      {item.targets.map((target, targetIndex) => (
                        <span key={`${item.object_id}-${targetIndex}`}>
                          {targetIndex > 0 && ', '}
                          <ProseText players={players} text={targetName(target, players)} />
                        </span>
                      ))}
                    </>
                  )}
                </em>
              </span>
            </div>
          )
        })}
      </div>
    </GameSheet>
  )
}
