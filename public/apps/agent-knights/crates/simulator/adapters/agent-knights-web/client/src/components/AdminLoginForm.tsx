import type { FormEvent } from 'react'
import { useState } from 'react'

import { apiErrorMessage } from '../api/client'
import { useLoginMutation } from '../hooks/useAuth'

interface AdminLoginFormProps {
  onSuccess?: () => void
  onCancel?: () => void
}

export const AdminLoginForm = ({ onSuccess, onCancel }: AdminLoginFormProps) => {
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [error, setError] = useState<string | null>(null)
  const login = useLoginMutation()

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setError(null)
    try {
      await login.mutateAsync({ username, password })
      onSuccess?.()
    } catch (caught) {
      setError(apiErrorMessage(caught))
    }
  }

  return (
    <form onSubmit={event => void submit(event)}>
      <div className="form-field">
        <label className="field-label" htmlFor="admin-username">
          Username
        </label>
        <input
          autoComplete="username"
          className="field-input"
          id="admin-username"
          value={username}
          onChange={event => setUsername(event.target.value)}
        />
      </div>
      <div className="form-field">
        <label className="field-label" htmlFor="admin-password">
          Password
        </label>
        <input
          autoComplete="current-password"
          className="field-input"
          id="admin-password"
          type="password"
          value={password}
          onChange={event => setPassword(event.target.value)}
        />
      </div>
      {error && <div className="auth-error">{error}</div>}
      <div className="auth-card-row">
        {onCancel && (
          <button className="btn" disabled={login.isPending} type="button" onClick={onCancel}>
            Cancel
          </button>
        )}
        <button className="btn primary grow" disabled={login.isPending} type="submit">
          {login.isPending ? 'Signing in…' : 'Sign in'}
        </button>
      </div>
    </form>
  )
}
