import { Accordion, Box, Code, List, Stack, Text } from '@mantine/core'
import type { ReactNode } from 'react'

import type { GameActionChoices, PendingGameAction, PublicPlayerState } from '../api/types'
import { objectDisplayName, playerDisplayName, targetDisplayName } from '../game/game-format'
import { ActionTimer } from './ActionTimer'
import { GameSheet } from './GameSheet'
import { ProseText } from './ProseText'

interface PendingModalProps {
  action: PendingGameAction
  players: PublicPlayerState[]
  objectNames: ReadonlyMap<number, string>
  onClose: () => void
}

const PendingSection = ({ title, children }: { title: string; children: ReactNode }) => (
  <Stack gap={4} py="sm">
    <Text c="dimmed" component="h4" fw={700} fz={11} lts="0.06em" m={0} tt="uppercase">
      {title}
    </Text>
    {children}
  </Stack>
)

const Body = ({ children }: { children: ReactNode }) => (
  <Text c="var(--mantine-color-dark-3)" m={0} size="xs">
    {children}
  </Text>
)

const ChoicesList = ({ children }: { children: ReactNode }) => (
  <List c="var(--mantine-color-dark-3)" size="xs" spacing={2}>
    {children}
  </List>
)

const ChoicesView = ({
  choices,
  players,
  objectNames,
}: {
  choices: GameActionChoices
  players: PublicPlayerState[]
  objectNames: ReadonlyMap<number, string>
}) => {
  switch (choices.kind) {
    case 'priority':
      return (
        <PendingSection title="Priority actions">
          <ChoicesList>
            {choices.actions.map(action => (
              <List.Item key={action.index}>
                <Code>{action.index}</Code> · {action.kind} — {action.label}
              </List.Item>
            ))}
          </ChoicesList>
        </PendingSection>
      )
    case 'boolean':
      return (
        <PendingSection title="Boolean">
          <Body>
            <ProseText players={players} text={choices.description} />
          </Body>
          <Body>
            Can accept: {choices.can_accept ? 'yes' : 'no'}
            {choices.source_name ? ` · Source: ${choices.source_name}` : ''}
          </Body>
        </PendingSection>
      )
    case 'number':
      return (
        <PendingSection title="Number">
          <Body>
            <ProseText players={players} text={choices.description} />
          </Body>
          <Body>
            Range: {choices.min}–{choices.max}
            {choices.is_x_value ? ' · X value' : ''}
          </Body>
        </PendingSection>
      )
    case 'text':
      return (
        <PendingSection title="Text">
          <Body>
            <ProseText players={players} text={choices.description} />
          </Body>
          {choices.placeholder && <Body>Placeholder: {choices.placeholder}</Body>}
          {choices.initial_value && <Body>Initial: {choices.initial_value}</Body>}
          {choices.allowed_names && choices.allowed_names.length > 0 && (
            <Body>Allowed: {choices.allowed_names.join(', ')}</Body>
          )}
        </PendingSection>
      )
    case 'objects':
      return (
        <PendingSection title="Objects">
          <Body>
            <ProseText players={players} text={choices.description} />
          </Body>
          <Body>
            Choose {choices.min}
            {choices.max !== null ? `–${choices.max}` : '+'}
            {choices.allow_partial_completion ? ' (partial completion allowed)' : ''}
          </Body>
          <ChoicesList>
            {choices.candidates.map(candidate => (
              <List.Item key={candidate.object_id}>
                {candidate.name}
                {candidate.legal ? '' : ' (illegal)'}
              </List.Item>
            ))}
          </ChoicesList>
        </PendingSection>
      )
    case 'options':
      return (
        <PendingSection title="Options">
          <Body>
            <ProseText players={players} text={choices.description} />
          </Body>
          <Body>
            Choose {choices.min}–{choices.max}
          </Body>
          <ChoicesList>
            {choices.options.map(option => (
              <List.Item key={option.index}>
                <Code>{option.index}</Code> {option.description}
                {option.legal ? '' : ' (illegal)'}
                {option.point_cost !== null ? ` · cost ${option.point_cost}` : ''}
                {option.repeatable ? ' · repeatable' : ''}
                {option.max_count !== null ? ` · max ${option.max_count}` : ''}
              </List.Item>
            ))}
          </ChoicesList>
        </PendingSection>
      )
    case 'order':
      return (
        <PendingSection title="Order">
          <Body>
            <ProseText players={players} text={choices.description} />
          </Body>
          <Body>{choices.private ? 'Private ordering' : 'Public ordering'}</Body>
          <ChoicesList>
            {choices.items.map(item => (
              <List.Item key={item.object_id}>{item.name}</List.Item>
            ))}
          </ChoicesList>
        </PendingSection>
      )
    case 'attackers':
      return (
        <PendingSection title="Attackers">
          {choices.options.length === 0 && <Body>No attackers offered.</Body>}
          <ChoicesList>
            {choices.options.map(option => (
              <List.Item key={option.creature}>
                {objectDisplayName(objectNames, option.creature)} →{' '}
                {option.valid_targets.length === 0
                  ? 'no legal targets'
                  : option.valid_targets
                      .map(target => targetDisplayName(target, players, objectNames))
                      .join(', ')}
                {option.must_attack ? ' · must attack' : ''}
              </List.Item>
            ))}
          </ChoicesList>
        </PendingSection>
      )
    case 'blockers':
      return (
        <PendingSection title="Blockers">
          {choices.options.length === 0 && <Body>No blocks offered.</Body>}
          <ChoicesList>
            {choices.options.map(option => (
              <List.Item key={option.attacker}>
                Attacker {objectDisplayName(objectNames, option.attacker)}: block with{' '}
                {option.valid_blockers.length === 0
                  ? 'none'
                  : option.valid_blockers
                      .map(blocker => objectDisplayName(objectNames, blocker))
                      .join(', ')}
                {option.min_blockers > 0 ? ` · min ${option.min_blockers}` : ''}
              </List.Item>
            ))}
          </ChoicesList>
        </PendingSection>
      )
    case 'distribution':
      return (
        <PendingSection title="Distribution">
          <Body>
            <ProseText players={players} text={choices.description} />
          </Body>
          <Body>
            Total {choices.total} · minimum {choices.min_per_target} per target
          </Body>
          <ChoicesList>
            {choices.targets.map(target => (
              <List.Item key={`${target.target.kind}-${target.name}`}>{target.name}</List.Item>
            ))}
          </ChoicesList>
        </PendingSection>
      )
    case 'colors':
      return (
        <PendingSection title="Colors">
          <Body>
            <ProseText players={players} text={choices.description} />
          </Body>
          <Body>
            Choose {choices.count}
            {choices.same_color ? ' · same color' : ''}
            {choices.distinct_colors ? ' · distinct colors' : ''}
          </Body>
          <Body>Available: {choices.available_colors.join(', ')}</Body>
        </PendingSection>
      )
    case 'counters':
      return (
        <PendingSection title="Counters">
          <Body>
            Target: {choices.target_name} · total {choices.min_total}–{choices.max_total}
          </Body>
          <ChoicesList>
            {choices.available.map(counter => (
              <List.Item key={counter.index}>
                <Code>{counter.index}</Code> {counter.name} — {counter.description} (available{' '}
                {counter.available})
              </List.Item>
            ))}
          </ChoicesList>
        </PendingSection>
      )
    case 'partition':
      return (
        <PendingSection title="Partition">
          <Body>
            <ProseText players={players} text={choices.description} />
          </Body>
          <Body>
            {choices.primary_label} / {choices.secondary_label}
          </Body>
          <ChoicesList>
            {choices.cards.map(card => (
              <List.Item key={card.object_id}>{card.name}</List.Item>
            ))}
          </ChoicesList>
        </PendingSection>
      )
    case 'proliferate':
      return (
        <PendingSection title="Proliferate">
          {choices.permanents.length > 0 && (
            <Body>Permanents: {choices.permanents.map(item => item.name).join(', ')}</Body>
          )}
          {choices.players.length > 0 && (
            <Body>Players: {choices.players.map(item => item.name).join(', ')}</Body>
          )}
        </PendingSection>
      )
    case 'targets':
      return (
        <PendingSection title="Targets">
          <Body>{choices.context}</Body>
          {choices.requirements.map((requirement, index) => (
            <Box key={`${requirement.description}-${index}`}>
              <Body>
                {requirement.description} · {requirement.min_targets}–{requirement.max_targets}{' '}
                targets
                {requirement.additional_target_budget !== null
                  ? ` · extra budget ${requirement.additional_target_budget}`
                  : ''}
              </Body>
              <ChoicesList>
                {requirement.legal_targets.map((target, targetIndex) => (
                  <List.Item key={`${requirement.description}-${targetIndex}`}>
                    {targetDisplayName(target, players, objectNames)}
                  </List.Item>
                ))}
              </ChoicesList>
            </Box>
          ))}
        </PendingSection>
      )
    case 'mana_payment':
      return (
        <PendingSection title="Mana payment">
          <Body>
            {choices.subject} · payable: {choices.payable ? 'yes' : 'no'}
            {choices.life_to_pay > 0 ? ` · pay ${choices.life_to_pay} life` : ''}
          </Body>
          {choices.mana_ability_steps.length > 0 && (
            <ChoicesList>
              {choices.mana_ability_steps.map((step, index) => (
                <List.Item key={`${step.source}-${step.ability_index}-${index}`}>
                  {step.source_name ?? objectDisplayName(objectNames, step.source)} · ability{' '}
                  {step.ability_index}
                </List.Item>
              ))}
            </ChoicesList>
          )}
          {choices.warnings.length > 0 && <Body>Warnings: {choices.warnings.join('; ')}</Body>}
        </PendingSection>
      )
    default: {
      const exhaustive: never = choices
      return (
        <PendingSection title="Unknown">
          <Body>{String(exhaustive)}</Body>
        </PendingSection>
      )
    }
  }
}

export const PendingModal = ({ action, players, objectNames, onClose }: PendingModalProps) => {
  const seatName = playerDisplayName(players, action.seat)
  return (
    <GameSheet opened title="Pending decision" onClose={onClose}>
      <Stack gap={0}>
        <PendingSection title="Decision">
          <Body>
            <Text className={`pn pn-${action.seat % 4}`} component="span">
              {seatName}
            </Text>
            {action.significant ? ' · significant' : ' · mechanical'}
          </Body>
          {action.prompt && (
            <Body>
              <ProseText players={players} text={action.prompt} />
            </Body>
          )}
          {action.expires_at && (
            <Box mt="xs">
              <ActionTimer expiresAt={action.expires_at} />
            </Box>
          )}
        </PendingSection>
        <ChoicesView choices={action.choices} objectNames={objectNames} players={players} />
        <PendingSection title="Next step">
          <Body>{action.next_step}</Body>
        </PendingSection>
        <Box py="sm">
          <Accordion radius="sm" variant="contained">
            <Accordion.Item value="submission-template">
              <Accordion.Control>Submission template</Accordion.Control>
              <Accordion.Panel>
                <Code block fz={11}>
                  {JSON.stringify(action.submission_template, null, 2)}
                </Code>
              </Accordion.Panel>
            </Accordion.Item>
          </Accordion>
        </Box>
      </Stack>
      <Text c="dimmed" fz="xs" mt="sm">
        Read-only omniscient spectator view.
      </Text>
    </GameSheet>
  )
}
