import { useCallback, useEffect, useState, type FormEvent } from "react";
import { LogOut, Pencil, Trash2, UserPlus } from "lucide-react";
import { Button, Dialog, Glass, IconButton, SelectField, TextField } from "@tonearm/design";
import { ApiError, api, formatDate, type Me, type Role, type User, type UserSummary } from "../api";

const ROLES = [
  { value: "user", label: "Listener" },
  { value: "admin", label: "Admin" },
];

function message(err: unknown, fallback: string) {
  return err instanceof ApiError ? err.message : fallback;
}

export function Users({ me }: { me: Me }) {
  const [users, setUsers] = useState<UserSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<UserSummary | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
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

  const signOut = async (u: User) => {
    setError(null);
    try {
      await api.signOutUser(u.id);
      setNotice(`${u.displayName ?? u.username} is signed out everywhere.`);
      await load();
    } catch (err) {
      setError(message(err, "They couldn't be signed out."));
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
      {notice && (
        <p className="admin-note" role="status">
          {notice}
        </p>
      )}
      {users && (
        <Glass className="admin-panel admin-panel--flush">
          <table className="ta-table admin-table">
            <thead>
              <tr>
                <th scope="col">User</th>
                <th scope="col">Role</th>
                <th scope="col">Last active</th>
                <th scope="col" data-numeric>
                  Signed in
                </th>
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
                    <span className="admin-user">
                      <span>
                        {u.displayName ?? u.username}
                        {u.id === me.id && <span className="admin-note"> · You</span>}
                      </span>
                      {u.displayName && <span className="ta-data ta-tertiary">{u.username}</span>}
                    </span>
                  </td>
                  <td data-label="Role">
                    <SelectField
                      label={`Role for ${u.username}`}
                      className="admin-cell-select"
                      value={u.role}
                      options={ROLES}
                      onChange={(e) => void changeRole(u, e.target.value as Role)}
                    />
                  </td>
                  <td data-label="Last active">
                    {u.lastSeenAt ? formatDate(u.lastSeenAt) : "Never"}
                  </td>
                  <td data-numeric data-label="Signed in">
                    {u.sessions}
                    {u.tokens > 0 && (
                      <span className="admin-note">
                        {" "}
                        · {u.tokens} {u.tokens === 1 ? "token" : "tokens"}
                      </span>
                    )}
                  </td>
                  <td data-label="Added">{formatDate(u.createdAt)}</td>
                  <td className="admin-actions">
                    <IconButton
                      label={`Edit ${u.username}`}
                      icon={<Pencil size={16} />}
                      onClick={() => setEditing(u)}
                    />
                    {u.sessions > 0 && u.id !== me.id && (
                      <IconButton
                        label={`Sign ${u.username} out everywhere`}
                        icon={<LogOut size={16} />}
                        onClick={() => void signOut(u)}
                      />
                    )}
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
      {editing && (
        <EditUser
          key={editing.id}
          user={editing}
          onClose={() => setEditing(null)}
          onSaved={() => {
            setEditing(null);
            void load();
          }}
        />
      )}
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

function EditUser({
  user,
  onClose,
  onSaved,
}: {
  user: User;
  onClose: () => void;
  onSaved: () => void;
}) {
  const [username, setUsername] = useState(user.username);
  const [displayName, setDisplayName] = useState(user.displayName ?? "");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    const change: { username?: string; displayName?: string; password?: string } = {};
    if (username.trim() !== user.username) change.username = username.trim();
    if (displayName.trim() !== (user.displayName ?? "")) change.displayName = displayName.trim();
    if (password) change.password = password;
    try {
      if (Object.keys(change).length) await api.updateUser(user.id, change);
      onSaved();
    } catch (err) {
      setError(message(err, "The changes couldn't be saved."));
    }
  };

  return (
    <Dialog open onClose={onClose} title={`Edit ${user.displayName ?? user.username}`}>
      <form className="admin-form" onSubmit={(e) => void submit(e)}>
        <TextField
          label="Username"
          hint="What they sign in with."
          autoComplete="off"
          autoCapitalize="none"
          required
          value={username}
          onChange={(e) => setUsername(e.target.value)}
        />
        <TextField
          label="Display name"
          hint="Shown in place of the username. Leave empty to use the username."
          value={displayName}
          onChange={(e) => setDisplayName(e.target.value)}
        />
        <TextField
          label="New password"
          type="password"
          autoComplete="new-password"
          minLength={8}
          hint="Leave empty to keep the current one. A new password signs them out everywhere."
          value={password}
          onChange={(e) => setPassword(e.target.value)}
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
            Save changes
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
