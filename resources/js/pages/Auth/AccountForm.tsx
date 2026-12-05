import { clearOfflineOwner } from '../../lib/offline-pins';
import { useEffect } from 'react';
import { Form, Link, usePage } from '@inertiajs/react';

type Mode = 'login' | 'register' | 'forgot' | 'reset' | 'verify' | 'expired';
interface Props { mode: Mode; email?: string; token?: string; google?: boolean }

const titles: Record<Mode, string> = { login: 'Sign in', register: 'Create account', forgot: 'Recover account', reset: 'Reset password', verify: 'Verify email', expired: 'Reset link expired' };
const paths: Record<Mode, string> = { login: '/login', register: '/register', forgot: '/forgot-password', reset: '/reset-password', verify: '/verify-email', expired: '/forgot-password' };
const field = 'w-full rounded-lg border border-zinc-300 bg-transparent px-3 py-2 dark:border-zinc-700';

export default function AccountForm({ mode, email, token, google }: Props) {
    const { status } = usePage().props;
    useEffect(()=>{if(mode!=='verify')clearOfflineOwner();},[mode]);
    if (mode === 'expired') {
        return <main className="mx-auto max-w-md space-y-4 p-8"><h1 className="text-xl font-semibold">This reset link is invalid or expired.</h1><Link className="text-indigo-500" href="/forgot-password">Request another link</Link></main>;
    }
    return (
        <main className="min-h-screen bg-zinc-100 p-6 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
            <section className="mx-auto mt-12 max-w-md space-y-5 rounded-xl border border-zinc-200 bg-white p-6 dark:border-zinc-800 dark:bg-zinc-900">
                <p className="text-sm font-semibold text-indigo-500">RoxiFile</p>
                <h1 className="text-2xl font-semibold">{titles[mode]}</h1>
                {typeof status === 'string' && <p role="status">{status}</p>}
                {mode === 'verify' && <p>Check your inbox at {email} for your verification link.</p>}
                <Form action={paths[mode]} method="post" resetOnSuccess={['password', 'password_confirmation']}>
                    {({ errors, processing }) => (
                        <div className="space-y-4">
                            {mode === 'register' && <label className="block">Name<input className={field} name="name" autoComplete="name" required maxLength={255} /></label>}
                            {mode !== 'verify' && <label className="block">Email<input className={field} name="email" type="email" autoComplete="username" required defaultValue={email} readOnly={mode === 'reset'} /></label>}
                            {mode === 'reset' && <input type="hidden" name="token" value={token ?? ''} />}
                            {['login', 'register', 'reset'].includes(mode) && <label className="block">Password<input className={field} name="password" type="password" required autoComplete={mode === 'login' ? 'current-password' : 'new-password'} /></label>}
                            {['register', 'reset'].includes(mode) && <label className="block">Confirm password<input className={field} name="password_confirmation" type="password" autoComplete="new-password" required /></label>}
                            {mode === 'login' && <label className="flex items-center gap-2"><input name="remember" type="checkbox" value="true" /> Remember me</label>}
                            {Object.entries(errors).map(([key, message]) => <p key={key} role="alert" className="text-sm text-red-600">{message}</p>)}
                            <button disabled={processing} className="w-full rounded-lg bg-indigo-600 px-4 py-2 font-semibold text-white disabled:opacity-50">{mode === 'verify' ? 'Resend verification link' : titles[mode]}</button>
                        </div>
                    )}
                </Form>
                {google && (mode === 'login' || mode === 'register') && <a className="block rounded-lg border px-4 py-2 text-center" href="/auth/google/redirect">Continue with Google</a>}
                <nav className="flex flex-wrap gap-4 text-sm text-indigo-500">
                    {mode !== 'login' && mode !== 'verify' && <Link href="/login">Sign in</Link>}
                    {mode === 'login' && <><Link href="/register">Create account</Link><Link href="/forgot-password">Forgot password?</Link></>}
                    {mode === 'verify' && <><Link href="/files">My files</Link><Link href="/logout" method="post" as="button" onClick={clearOfflineOwner}>Sign out</Link></>}
                </nav>
            </section>
        </main>
    );
}
