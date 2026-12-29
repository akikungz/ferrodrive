export interface EditingIdpState {
  isNew: boolean;
  id: string;
  name: string;
  kind: 'oidc' | 'ldap';
  enabled: boolean;
  priority: number;
  config: Record<string, any>;
  secret: string;
  hasSecret: boolean;
}

export const DEFAULT_OIDC = {
  issuerUrl: '',
  clientId: '',
  scopes: 'openid profile email',
  redirectUrl: '',
  usernameClaim: 'preferred_username',
  groupsClaim: 'groups',
  allowedGroup: '',
  adminGroup: '',
};

export const DEFAULT_LDAP = {
  url: 'ldaps://ldap.example.com:636',
  startTls: false,
  skipTlsVerify: false,
  bindDn: '',
  directBindTemplate: '',
  userBaseDn: 'ou=users,dc=example,dc=com',
  userFilter: '(&(objectClass=person)(|(uid={username})(mail={username})(sAMAccountName={username})))',
  attrUsername: 'uid',
  attrDisplayName: 'cn',
  attrEmail: 'mail',
  attrGroups: 'memberOf',
  allowedGroup: '',
  adminGroup: '',
};
