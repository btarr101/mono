import type { PublicPlayerState, StackObjectView } from '../api/types'
import { playerDisplayName, targetDisplayName } from '../game/game-format'
import { CardArt } from './CardArt'
import { EmptyZone } from './EmptyZone'
import { GameSheet } from './GameSheet'
import { ProseText } from './ProseText'

interface StackModalProps {
  onClose: () => void
  stack: StackObjectView[]
  players: PublicPlayerState[]
  objectNames: ReadonlyMap<number, string>
}

export const StackModal = ({ onClose, stack, players, objectNames }: StackModalProps) => {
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
          const controller = playerDisplayName(players, item.controller)
          return (
            <div className="stack-item" key={item.object_id}>
              <div className="stack-art">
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
                          <ProseText
                            players={players}
                            text={targetDisplayName(target, players, objectNames)}
                          />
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
