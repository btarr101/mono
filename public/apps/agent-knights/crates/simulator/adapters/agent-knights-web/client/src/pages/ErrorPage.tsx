import { Link, useRouteError } from 'react-router'

import { apiErrorMessage } from '../api/client'

export const ErrorPage = () => {
  const error = useRouteError()

  return (
    <div className="page-wrap">
      <div className="auth-card narrow-card">
        <h1>Something went wrong</h1>
        <p>The requested screen failed to load.</p>
        <pre className="prompt-block">{apiErrorMessage(error)}</pre>
        <div className="auth-actions">
          <Link className="btn" to="/">
            ← Live tables
          </Link>
        </div>
      </div>
    </div>
  )
}
