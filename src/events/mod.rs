use laravel::event::Event;

#[derive(Event)]
pub struct ExampleEvent {
    pub id: u64,
}

#[derive(Event)]
pub struct TransferMaintenanceCompleted {
    pub expired: u64,
    pub pruned: u64,
    pub retired: u64,
}
