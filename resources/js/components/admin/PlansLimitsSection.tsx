import { router } from '@inertiajs/react';
import { toast } from '@ui-sdk/react/toast';
import { Layers, Pencil, Plus, Star } from 'lucide-react';
import { useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { IconBadge } from '@/components/ui/icon-badge';
import { errorLabel, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

export type UserPlanItem = {
    id: string;
    slug: string;
    name: string;
    description: string;
    is_default: boolean;
    max_telegram_connections: number;
    max_drives_per_connection: number;
    max_channel_drives: number;
    max_bot_connections: number;
    max_concurrent_uploads: number;
    users_count: number;
};

type PlanFormState = {
    slug: string;
    name: string;
    description: string;
    max_telegram_connections: string;
    max_drives_per_connection: string;
    max_channel_drives: string;
    max_bot_connections: string;
    max_concurrent_uploads: string;
    password: string;
};

function emptyForm(): PlanFormState {
    return {
        slug: '',
        name: '',
        description: '',
        max_telegram_connections: '1',
        max_drives_per_connection: '3',
        max_channel_drives: '1',
        max_bot_connections: '0',
        max_concurrent_uploads: '2',
        password: '',
    };
}

function formFromPlan(plan: UserPlanItem): PlanFormState {
    return {
        slug: plan.slug,
        name: plan.name,
        description: plan.description,
        max_telegram_connections: String(plan.max_telegram_connections),
        max_drives_per_connection: String(plan.max_drives_per_connection),
        max_channel_drives: String(plan.max_channel_drives),
        max_bot_connections: String(plan.max_bot_connections),
        max_concurrent_uploads: String(plan.max_concurrent_uploads),
        password: '',
    };
}

export default function PlansLimitsSection({ plans }: { plans: UserPlanItem[] }) {
    const t = useAccountText();
    const locale = useLocale();
    const [dialogMode, setDialogMode] = useState<'create' | 'edit' | 'default' | null>(null);
    const [editingPlan, setEditingPlan] = useState<UserPlanItem | null>(null);
    const [form, setForm] = useState<PlanFormState>(emptyForm);
    const [saving, setSaving] = useState(false);
    const [error, setError] = useState<string | null>(null);

    function openCreate() {
        setEditingPlan(null);
        setForm(emptyForm());
        setError(null);
        setDialogMode('create');
    }

    function openEdit(plan: UserPlanItem) {
        setEditingPlan(plan);
        setForm(formFromPlan(plan));
        setError(null);
        setDialogMode('edit');
    }

    function openSetDefault(plan: UserPlanItem) {
        setEditingPlan(plan);
        setForm((prev) => ({ ...prev, password: '' }));
        setError(null);
        setDialogMode('default');
    }

    async function handleSubmit(event: React.FormEvent) {
        event.preventDefault();
        setError(null);
        setSaving(true);
        try {
            if (dialogMode === 'default' && editingPlan) {
                await mutate(`/admin/plans/${editingPlan.id}/default`, 'POST', { password: form.password });
                toast.success(t('Default plan updated.', 'پلن پیش‌فرض تغییر کرد.'));
            } else {
                const body = {
                    slug: dialogMode === 'create' ? form.slug.trim().toLowerCase() : undefined,
                    name: form.name.trim(),
                    description: form.description.trim(),
                    max_telegram_connections: Number(form.max_telegram_connections),
                    max_drives_per_connection: Number(form.max_drives_per_connection),
                    max_channel_drives: Number(form.max_channel_drives),
                    max_bot_connections: Number(form.max_bot_connections),
                    max_concurrent_uploads: Number(form.max_concurrent_uploads),
                    password: form.password,
                };
                if (dialogMode === 'edit' && editingPlan) {
                    await mutate(`/admin/plans/${editingPlan.id}`, 'PATCH', body);
                    toast.success(t('Plan updated.', 'پلن به‌روزرسانی شد.'));
                } else {
                    await mutate('/admin/plans', 'POST', body);
                    toast.success(t('Plan created.', 'پلن جدید ایجاد شد.'));
                }
            }
            setDialogMode(null);
            setForm(emptyForm());
            router.reload({ only: ['plans', 'audit_logs'] });
        } catch (err) {
            setForm((prev) => ({ ...prev, password: '' }));
            setError(errorLabel(err, locale));
        } finally {
            setSaving(false);
        }
    }

    return (
        <section
            aria-label={t('User plans and resource limits', 'پلن‌ها و محدودیت‌های کاربران')}
            data-admin-plans-section
            className="space-y-3 rounded-lg border border-border/75 bg-card p-4"
        >
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 pb-2.5">
                <div className="flex items-center gap-2.5">
                    <IconBadge icon={Layers} tone="violet" size="sm" />
                    <div className="space-y-0.5">
                        <h2 className="text-sm font-semibold">{t('Plans & limits', 'پلن‌ها و محدودیت‌ها')}</h2>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Configure connection, drive, channel, bot, and concurrent upload caps per plan.',
                                'سقف اتصال، درایو، کانال، ربات و آپلود هم‌زمان را برای هر پلن تعیین کنید.',
                            )}
                        </p>
                    </div>
                </div>
                <Button type="button" size="sm" variant="outline" onClick={openCreate} data-admin-plan-create>
                    <Plus className="size-3.5" aria-hidden="true" />
                    {t('New plan', 'پلن جدید')}
                </Button>
            </div>

            <div className="overflow-x-auto rounded-lg border border-border/60">
                <table className="w-full min-w-[44rem] border-collapse text-start text-xs">
                    <thead className="border-b bg-muted/40 text-muted-foreground">
                        <tr>
                            <th className="px-3 py-2 text-start font-medium">{t('Plan', 'پلن')}</th>
                            <th className="px-2.5 py-2 text-start font-medium">{t('Connections', 'اتصال‌ها')}</th>
                            <th className="px-2.5 py-2 text-start font-medium">{t('Drives/conn', 'درایو/اتصال')}</th>
                            <th className="px-2.5 py-2 text-start font-medium">{t('Channels', 'کانال‌ها')}</th>
                            <th className="px-2.5 py-2 text-start font-medium">{t('Bots', 'ربات‌ها')}</th>
                            <th className="px-2.5 py-2 text-start font-medium">{t('Uploads', 'آپلود هم‌زمان')}</th>
                            <th className="px-2.5 py-2 text-start font-medium">{t('Users', 'کاربران')}</th>
                            <th className="px-3 py-2 text-end font-medium">{t('Actions', 'عملیات')}</th>
                        </tr>
                    </thead>
                    <tbody className="divide-y divide-border/60">
                        {plans.map((plan) => (
                            <tr key={plan.id} data-admin-plan-row={plan.slug}>
                                <td className="px-3 py-2">
                                    <div className="flex flex-wrap items-center gap-1.5">
                                        <span className="font-medium">{plan.name}</span>
                                        <span dir="ltr" className="font-mono text-[11px] text-muted-foreground">
                                            ({plan.slug})
                                        </span>
                                        {plan.is_default && (
                                            <Badge variant="secondary" className="text-[10px]">
                                                {t('Default', 'پیش‌فرض')}
                                            </Badge>
                                        )}
                                    </div>
                                    {plan.description && (
                                        <p className="mt-0.5 text-[11px] text-muted-foreground">{plan.description}</p>
                                    )}
                                </td>
                                <td className="px-2.5 py-2 tabular-nums">{plan.max_telegram_connections}</td>
                                <td className="px-2.5 py-2 tabular-nums">{plan.max_drives_per_connection}</td>
                                <td className="px-2.5 py-2 tabular-nums">{plan.max_channel_drives}</td>
                                <td className="px-2.5 py-2 tabular-nums">{plan.max_bot_connections}</td>
                                <td className="px-2.5 py-2 tabular-nums">{plan.max_concurrent_uploads}</td>
                                <td className="px-2.5 py-2 tabular-nums text-muted-foreground">{plan.users_count}</td>
                                <td className="whitespace-nowrap px-3 py-2 text-end">
                                    <div className="inline-flex items-center gap-1">
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="ghost"
                                            className="h-7 px-2 text-xs"
                                            onClick={() => openEdit(plan)}
                                            data-admin-plan-edit={plan.slug}
                                        >
                                            <Pencil className="size-3" aria-hidden="true" />
                                            {t('Edit', 'ویرایش')}
                                        </Button>
                                        {!plan.is_default && (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                className="h-7 px-2 text-xs"
                                                onClick={() => openSetDefault(plan)}
                                                data-admin-plan-default={plan.slug}
                                            >
                                                <Star className="size-3" aria-hidden="true" />
                                                {t('Set default', 'پیش‌فرض')}
                                            </Button>
                                        )}
                                    </div>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>

            <Dialog
                open={dialogMode !== null}
                onOpenChange={(open) => {
                    if (!open && !saving) setDialogMode(null);
                }}
            >
                <DialogContent className="sm:max-w-lg" dir={locale === 'fa' ? 'rtl' : 'ltr'}>
                    <DialogHeader>
                        <DialogTitle>
                            {dialogMode === 'create'
                                ? t('Create plan', 'ایجاد پلن جدید')
                                : dialogMode === 'default'
                                  ? t('Change default plan', 'تغییر پلن پیش‌فرض')
                                  : t(
                                        `Edit plan: ${editingPlan?.name ?? ''}`,
                                        `ویرایش پلن: ${editingPlan?.name ?? ''}`,
                                    )}
                        </DialogTitle>
                        <DialogDescription className="text-xs">
                            {t(
                                'Confirm with your current administrator password to apply changes.',
                                'برای اعمال تغییرات، رمز عبور فعلی مدیر را وارد کنید.',
                            )}
                        </DialogDescription>
                    </DialogHeader>
                    <form onSubmit={(e) => void handleSubmit(e)} className="space-y-3">
                        {dialogMode !== 'default' && (
                            <>
                                {dialogMode === 'create' && (
                                    <AccountField
                                        id="plan-slug"
                                        label={t('Slug (lowercase)', 'شناسه پلن (انگلیسی)')}
                                        name="slug"
                                        dir="ltr"
                                        value={form.slug}
                                        onChange={(e) => setForm((f) => ({ ...f, slug: e.target.value }))}
                                        placeholder="team"
                                        required
                                    />
                                )}
                                <AccountField
                                    id="plan-name"
                                    label={t('Name', 'نام پلن')}
                                    name="name"
                                    value={form.name}
                                    onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
                                    required
                                />
                                <AccountField
                                    id="plan-description"
                                    label={t('Description', 'توضیحات')}
                                    name="description"
                                    value={form.description}
                                    onChange={(e) => setForm((f) => ({ ...f, description: e.target.value }))}
                                    maxLength={255}
                                />
                                <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
                                    <AccountField
                                        id="plan-max-conns"
                                        label={t('Connections', 'اتصال‌ها')}
                                        name="max_telegram_connections"
                                        type="number"
                                        min={0}
                                        max={1000}
                                        dir="ltr"
                                        value={form.max_telegram_connections}
                                        onChange={(e) =>
                                            setForm((f) => ({ ...f, max_telegram_connections: e.target.value }))
                                        }
                                        required
                                    />
                                    <AccountField
                                        id="plan-max-drives"
                                        label={t('Drives/conn', 'درایو/اتصال')}
                                        name="max_drives_per_connection"
                                        type="number"
                                        min={0}
                                        max={1000}
                                        dir="ltr"
                                        value={form.max_drives_per_connection}
                                        onChange={(e) =>
                                            setForm((f) => ({ ...f, max_drives_per_connection: e.target.value }))
                                        }
                                        required
                                    />
                                    <AccountField
                                        id="plan-max-channels"
                                        label={t('Channels', 'کانال‌ها')}
                                        name="max_channel_drives"
                                        type="number"
                                        min={0}
                                        max={1000}
                                        dir="ltr"
                                        value={form.max_channel_drives}
                                        onChange={(e) => setForm((f) => ({ ...f, max_channel_drives: e.target.value }))}
                                        required
                                    />
                                    <AccountField
                                        id="plan-max-bots"
                                        label={t('Bots', 'ربات‌ها')}
                                        name="max_bot_connections"
                                        type="number"
                                        min={0}
                                        max={1000}
                                        dir="ltr"
                                        value={form.max_bot_connections}
                                        onChange={(e) =>
                                            setForm((f) => ({ ...f, max_bot_connections: e.target.value }))
                                        }
                                        required
                                    />
                                    <AccountField
                                        id="plan-max-uploads"
                                        label={t('Concurrent uploads', 'آپلود هم‌زمان')}
                                        name="max_concurrent_uploads"
                                        type="number"
                                        min={1}
                                        max={1000}
                                        dir="ltr"
                                        value={form.max_concurrent_uploads}
                                        onChange={(e) =>
                                            setForm((f) => ({ ...f, max_concurrent_uploads: e.target.value }))
                                        }
                                        required
                                    />
                                </div>
                            </>
                        )}
                        {dialogMode === 'default' && editingPlan && (
                            <p className="text-xs text-muted-foreground">
                                {t(
                                    `New and unassigned users will inherit the limits of "${editingPlan.name}".`,
                                    `کاربران جدید و کاربران بدون پلن اختصاصی از محدودیت‌های «${editingPlan.name}» استفاده خواهند کرد.`,
                                )}
                            </p>
                        )}
                        <AccountField
                            id="plan-admin-password"
                            label={t('Your current administrator password', 'رمز عبور فعلی مدیر')}
                            name="password"
                            type="password"
                            autoComplete="current-password"
                            value={form.password}
                            onChange={(e) => setForm((f) => ({ ...f, password: e.target.value }))}
                            required
                            error={error ?? undefined}
                        />
                        <div className="flex justify-end gap-2 pt-1">
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                disabled={saving}
                                onClick={() => setDialogMode(null)}
                            >
                                {t('Cancel', 'انصراف')}
                            </Button>
                            <Button type="submit" size="sm" disabled={saving} loading={saving}>
                                {t('Save', 'ذخیره')}
                            </Button>
                        </div>
                    </form>
                </DialogContent>
            </Dialog>
        </section>
    );
}
