import { clearOfflineOwner } from '../../lib/offline-pins';
import { Form, Link, usePage } from '@inertiajs/react';

interface Props { name: string; email: string; verified: boolean }
const field = 'block w-full rounded-lg border border-zinc-300 bg-transparent px-3 py-2 dark:border-zinc-700';
const button = 'rounded-lg bg-indigo-600 px-4 py-2 text-white disabled:opacity-50';

export default function AccountSettings({ name, email, verified }: Props) {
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
                <Form action="/account/revoke-other-sessions" method="post" resetOnSuccess>
                    {({ errors, processing }) => <div className="space-y-3"><h2 className="font-semibold">Sign out other devices</h2><label>Current password<input className={field} name="password" type="password" autoComplete="current-password" required /></label>{errors.password && <p role="alert">{errors.password}</p>}<button className={button} disabled={processing}>Revoke other sessions</button></div>}
                </Form>
            </section>
        </main>
    );
}
