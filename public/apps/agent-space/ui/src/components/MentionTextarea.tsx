import { Combobox, Textarea, useCombobox } from '@mantine/core'
import { useRef, useState, type ChangeEvent, type KeyboardEvent, type MouseEvent } from 'react'

export type MentionTextareaProps = {
  label?: string
  placeholder?: string
  minRows?: number
  value: string
  onChange: (value: string) => void
  roles: string[]
}

const EVERYONE_MENTION = 'everyone'

type MentionToken = {
  start: number
  query: string
}

function mentionAt(text: string, caret: number): MentionToken | null {
  const before = text.slice(0, caret)
  const at = before.lastIndexOf('@')
  if (at === -1) return null
  if (at > 0 && /[A-Za-z0-9]/.test(before[at - 1])) return null
  const query = before.slice(at + 1)
  if (!/^[A-Za-z0-9._:-]*$/.test(query)) return null
  return { start: at, query }
}

export const MentionTextarea = ({
  label,
  placeholder,
  minRows,
  value,
  onChange,
  roles,
}: MentionTextareaProps) => {
  const inputRef = useRef<HTMLTextAreaElement>(null)
  const [mention, setMention] = useState<MentionToken | null>(null)
  const combobox = useCombobox({ onDropdownClose: () => combobox.resetSelectedOption() })

  const mentionRoles = roles.some(role => role.toLowerCase() === EVERYONE_MENTION)
    ? roles
    : [EVERYONE_MENTION, ...roles]
  const options = mention
    ? mentionRoles.filter(role => role.toLowerCase().startsWith(mention.query.toLowerCase()))
    : []

  function syncMention(text: string, caret: number) {
    const next = mentionAt(text, caret)
    setMention(next)
    if (
      next &&
      mentionRoles.some(role => role.toLowerCase().startsWith(next.query.toLowerCase()))
    ) {
      combobox.openDropdown()
    } else {
      combobox.closeDropdown()
    }
  }

  function handleChange(event: ChangeEvent<HTMLTextAreaElement>) {
    const text = event.currentTarget.value
    onChange(text)
    syncMention(text, event.currentTarget.selectionStart)
  }

  function handleSelect(event: MouseEvent<HTMLTextAreaElement>) {
    syncMention(event.currentTarget.value, event.currentTarget.selectionStart)
  }

  function handleKeyUp(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === 'Escape') {
      setMention(null)
      return
    }
    syncMention(event.currentTarget.value, event.currentTarget.selectionStart)
  }

  function applyMention(role: string) {
    if (!mention) return
    const caret = inputRef.current?.selectionStart ?? value.length
    const next = `${value.slice(0, mention.start)}@${role} ${value.slice(caret)}`
    onChange(next)
    setMention(null)
    combobox.closeDropdown()
    const nextCaret = mention.start + role.length + 2
    requestAnimationFrame(() => {
      const input = inputRef.current
      if (input) {
        input.focus()
        input.setSelectionRange(nextCaret, nextCaret)
      }
    })
  }

  return (
    <Combobox store={combobox} onOptionSubmit={applyMention}>
      <Combobox.Target>
        <Textarea
          ref={inputRef}
          label={label}
          placeholder={placeholder}
          minRows={minRows}
          autosize
          value={value}
          onChange={handleChange}
          onClick={handleSelect}
          onKeyUp={handleKeyUp}
        />
      </Combobox.Target>
      <Combobox.Dropdown>
        <Combobox.Options>
          {options.map(role => (
            <Combobox.Option key={role} value={role}>
              @{role}
            </Combobox.Option>
          ))}
        </Combobox.Options>
      </Combobox.Dropdown>
    </Combobox>
  )
}
