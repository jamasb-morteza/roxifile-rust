use laravel::hash::Password;

pub(crate) struct LoginDto {
    pub email: String,
    pub password: Password,
    pub remember: bool,
}

pub(crate) struct RegisterUserDto {
    pub name: String,
    pub email: String,
    pub password: Password,
}

pub(crate) struct SendPasswordResetLinkDto {
    pub email: String,
}

pub(crate) struct ResetPasswordDto {
    pub email: String,
    pub token: String,
    pub password: Password,
}
