import { useCallback, useEffect, useState, type FormEvent } from "react";
import { KeyRound, Trash2, UserPlus } from "lucide-react";
import { Button, Dialog, Glass, IconButton, SelectField, TextField } from "@tonearm/design";
import { ApiError, api, formatDate, type Me, type Role, type User } from "../api";

const ROLES = [
  { value: "user", label: "Listener" },
  { value: "admin", label: "Admin" },
];

function message(err: unknown, fallback: string) {
  return err instanceof ApiError ? err.message : fallback;
}

export function Users({ me }: { me: Me }) {
  const [users, setUsers] = useState<User[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [resetting, setResetting] = useState<User | null>(null);
  const [deleting, setDeleting] = useState<User | null>(null);

  const load = useCallback(async () => setUsers(await api.users()), []);
  useEffect(() => {
    api.users().then(setUsers, (e: unknown) => setError(message(e, "Users couldn't be loaded.")));
  }, []);

  const changeRole = async (u: User, role: Role) => {
    setError(null);
    try {
      await api.updateUser(u.id, { role });
      await load();
    } catch (err) {
      setError(message(err, "The role couldn't be changed."));
    }
  };

  return (
    <div className="admin-stack">
      <div className="admin-row">
        <p className="ta-secondary">
          Listeners can browse and play. Admins also manage folders, scans and accounts.
        </p>
        <Button variant="primary" icon={<UserPlus size={16} />} onClick={() => setAdding(true)}>
          Add user
        </Button>
      </div>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {users && (
        <Glass className="admin-panel admin-panel--flush">
          <table className="ta-table">
            <thead>
              <tr>
                <th scope="col">Username</th>
                <th scope="col">Role</th>
                <th scope="col">Added</th>
                <th scope="col">
                  <span className="ta-visually-hidden">Actions</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {users.map((u) => (
                <tr key={u.id}>
                  <td>
                    {u.username}
                    {u.id === me.id && <span className="admin-note"> · You</span>}
                  </td>
                  <td>
                    <SelectField
                      label={`Role for ${u.username}`}
                      className="admin-cell-select"
                      value={u.role}
                      options={ROLES}
                      onChange={(e) => void changeRole(u, e.target.value as Role)}
                    />
                  </td>
                  <td>{formatDate(u.createdAt)}</td>
                  <td className="admin-actions">
                    <IconButton
                      label={`Set a new password for ${u.username}`}
                      icon={<KeyRound size={16} />}
                      onClick={() => setResetting(u)}
                    />
                    {u.id !== me.id && (
                      <IconButton
                        label={`Delete ${u.username}`}
                        icon={<Trash2 size={16} />}
                        onClick={() => setDeleting(u)}
                      />
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </Glass>
      )}

      <AddUser open={adding} onClose={() => setAdding(false)} onAdded={() => void load()} />
      <ResetPassword user={resetting} onClose={() => setResetting(null)} />
      <DeleteUser
        user={deleting}
        onClose={() => setDeleting(null)}
        onDeleted={() => {
          setDeleting(null);
          void load();
        }}
      />
    </div>
  );
}

function AddUser({
  open,
  onClose,
  onAdded,
}: {
  open: boolean;
  onClose: () => void;
  onAdded: () => void;
}) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [role, setRole] = useState<Role>("user");
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      await api.createUser(username.trim(), password, role);
      setUsername("");
      setPassword("");
      setRole("user");
      onAdded();
      onClose();
    } catch (err) {
      setError(message(err, "The user couldn't be added."));
    }
  };

  return (
    <Dialog open={open} onClose={onClose} title="Add a user">
      <form className="admin-form" onSubmit={(e) => void submit(e)}>
        <TextField
          label="Username"
          autoComplete="off"
          autoCapitalize="none"
          required
          value={username}
          onChange={(e) => setUsername(e.target.value)}
        />
        <TextField
          label="Password"
          type="password"
          autoComplete="new-password"
          minLength={8}
          hint="At least 8 characters. They can change it after signing in."
          required
          value={password}
          onChange={(e) => setPassword(e.target.value)}
        />
        <SelectField
          label="Role"
          value={role}
          options={ROLES}
          onChange={(e) => setRole(e.target.value as Role)}
        />
        {error && (
          <p className="admin-error" role="alert">
            {error}
          </p>
        )}
        <div className="admin-row admin-row--end">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" variant="primary">
            Add user
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function ResetPassword({ user, onClose }: { user: User | null; onClose: () => void }) {
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!user) return;
    setError(null);
    try {
      await api.updateUser(user.id, { password });
      setPassword("");
      onClose();
    } catch (err) {
      setError(message(err, "The password couldn't be changed."));
    }
  };

  return (
    <Dialog
      open={user !== null}
      onClose={onClose}
      title={`New password for ${user?.username ?? ""}`}
    >
      <form className="admin-form" onSubmit={(e) => void submit(e)}>
        <p className="ta-secondary">
          They are signed out everywhere and sign in again with this password.
        </p>
        <TextField
          label="New password"
          type="password"
          autoComplete="new-password"
          minLength={8}
          required
          value={password}
          error={error}
          onChange={(e) => setPassword(e.target.value)}
        />
        <div className="admin-row admin-row--end">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" variant="primary">
            Set password
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function DeleteUser({
  user,
  onClose,
  onDeleted,
}: {
  user: User | null;
  onClose: () => void;
  onDeleted: () => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const confirm = async () => {
    if (!user) return;
    try {
      await api.deleteUser(user.id);
      setError(null);
      onDeleted();
    } catch (err) {
      setError(message(err, "The user couldn't be deleted."));
    }
  };
  return (
    <Dialog
      open={user !== null}
      onClose={onClose}
      title={`Delete ${user?.username ?? ""}?`}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>
            Keep user
          </Button>
          <Button variant="primary" onClick={() => void confirm()}>
            Delete user
          </Button>
        </>
      }
    >
      <p>
        Their account, sessions and API tokens are removed. The music library isn&apos;t affected.
      </p>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
    </Dialog>
  );
}
