import { clearOfflineOwner } from '../../lib/offline-pins';
import { Form, Link, usePage } from '@inertiajs/react';

interface WebSession { current: boolean; ip_address: string | null; user_agent: string | null; last_activity_unix: string }
interface TelegramConnection { id: string; kind: string; state: string; account_id: string | null; home_dc: number | null; in_use: boolean }
interface Props { name: string; email: string; verified: boolean; session_inventory_supported: boolean; sessions: WebSession[]; telegram_connections: TelegramConnection[] }
const field = 'block w-full rounded-lg border border-zinc-300 bg-transparent px-3 py-2 dark:border-zinc-700';
const button = 'rounded-lg bg-indigo-600 px-4 py-2 text-white disabled:opacity-50';

export default function AccountSettings({ name, email, verified, session_inventory_supported, sessions, telegram_connections }: Props) {
    const { status } = usePage().props;
    return (
        <main className="min-h-screen bg-zinc-100 p-6 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
            <section className="mx-auto max-w-xl space-y-6 rounded-xl border border-zinc-200 bg-white p-6 dark:border-zinc-800 dark:bg-zinc-900">
                <nav className="flex justify-between text-indigo-500"><Link href="/files">My files</Link><Link href="/logout" method="post" as="button" onClick={clearOfflineOwner}>Sign out</Link></nav>
                <h1 className="text-2xl font-semibold">Account security</h1>
                {typeof status === 'string' && <p role="status">{status}</p>}
                <p>{email} · {verified ? 'Verified' : <Link href="/verify-email">Verify email</Link>}</p>
                <Form action="/account/profile" method="patch">
                    {({ errors, processing }) => <div className="space-y-3"><label>Name<input className={field} name="name" defaultValue={name} required maxLength={255} /></label>{errors.name && <p role="alert">{errors.name}</p>}<button className={button} disabled={processing}>Save profile</button></div>}
                </Form>
                <Form action="/account/password" method="put" resetOnSuccess>
                    {({ errors, processing }) => <div className="space-y-3"><h2 className="font-semibold">Change password</h2><label>Current password<input className={field} name="current_password" type="password" autoComplete="current-password" required /></label><label>New password<input className={field} name="password" type="password" autoComplete="new-password" required /></label><label>Confirm new password<input className={field} name="password_confirmation" type="password" autoComplete="new-password" required /></label>{Object.entries(errors).map(([key, message]) => <p key={key} role="alert">{message}</p>)}<button className={button} disabled={processing}>Change password</button></div>}
                </Form>
                <Form action="/account/confirm-password" method="post" resetOnSuccess>
                    {({ errors, processing }) => <div className="space-y-3"><h2 className="font-semibold">Confirm sensitive operations</h2><label>Current password<input className={field} name="password" type="password" autoComplete="current-password" required /></label>{errors.password && <p role="alert">{errors.password}</p>}<button className={button} disabled={processing}>Confirm for five minutes</button></div>}
                </Form>
                <section className="space-y-3">
                    <h2 className="font-semibold">Telegram storage connections</h2>
                    <p className="text-sm text-zinc-600 dark:text-zinc-400">Connection setup is managed from the command line in this release.</p>
                    {telegram_connections.length === 0 ? <p className="text-sm">No connections are linked.</p> : <ul className="space-y-3">{telegram_connections.map((connection) => <li key={connection.id} className="rounded-lg border border-zinc-200 p-3 text-sm dark:border-zinc-700"><p className="font-medium">{connection.kind === 'personal' ? 'Personal account' : 'Bot connection'} #{connection.id}</p><p>Status: {connection.state}{connection.in_use ? ' · In use' : ''}</p>{connection.account_id && <p>Telegram account: {connection.account_id}</p>}{connection.home_dc !== null && <p>Verified home DC: {connection.home_dc}</p>}</li>)}</ul>}
                </section>
                <section className="space-y-3">
                    <h2 className="font-semibold">Recent active sessions</h2>
                    {session_inventory_supported && <p className="text-sm text-zinc-600 dark:text-zinc-400">Showing up to 25 recent sessions. The password-confirmed action below signs out every other device.</p>}
                    {!session_inventory_supported ? <p className="text-sm text-zinc-600 dark:text-zinc-400">Session details are available with the default database session table.</p> : sessions.length === 0 ? <p className="text-sm text-zinc-600 dark:text-zinc-400">No active sessions found.</p> : <ul className="space-y-3">{sessions.map((session, index) => <li key={`${session.last_activity_unix}-${index}`} className="rounded-lg border border-zinc-200 p-3 text-sm dark:border-zinc-700"><p className="font-medium">{session.current ? 'Current device' : 'Other device'}</p><p>{session.user_agent || 'Unknown browser'} · {session.ip_address || 'Unknown address'}</p><p className="text-zinc-600 dark:text-zinc-400">Last active {new Date(Number(session.last_activity_unix) * 1000).toLocaleString()}</p></li>)}</ul>}
                </section>
                <Form action="/account/revoke-other-sessions" method="post" resetOnSuccess>
                    {({ errors, processing }) => <div className="space-y-3"><h2 className="font-semibold">Sign out other devices</h2><p className="text-sm text-zinc-600 dark:text-zinc-400">This signs out every other session and invalidates its remembered login. The current session stays active.</p><label>Current password<input className={field} name="password" type="password" autoComplete="current-password" required /></label>{errors.password && <p role="alert">{errors.password}</p>}<button className={button} disabled={processing}>Sign out other devices</button></div>}
                </Form>
            </section>
        </main>
    );
}
