import { Link, useRouteError } from 'react-router'

export const ErrorPage = () => {
  const error = useRouteError()

  return (
    <div className="page-wrap">
      <div className="auth-card" style={{ maxWidth: 520 }}>
        <h1>Something went wrong</h1>
        <p>The requested screen failed to load.</p>
        <pre className="prompt-block">{String(error)}</pre>
        <div style={{ marginTop: 14 }}>
          <Link className="btn" to="/">
            ← Live tables
          </Link>
        </div>
      </div>
    </div>
  )
}
