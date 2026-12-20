package flow;

public final class Flow {
    private Object field;

    public Object choose(Object input, boolean keep) {
        Object value = input;
        value = keep ? value : null;
        return value;
    }

    public Object nested(Object input, boolean fresh, boolean keep) {
        Object value = input;
        if (value != null) {
            field = value;
        } else {
            value = new Object();
            if (fresh) {
                value = keep ? value : null;
            }
        }
        return value;
    }

    public String unchanged() {
        String value = "start";
        value = value;
        return value;
    }

    public String finalWrite() {
        String value = null;
        value = "last";
        return value;
    }

    public String dropped() {
        String value = "before";
        value = null;
        return value;
    }

    public String guarded(String value) {
        if (value == null) throw new IllegalArgumentException();
        return value;
    }

    public String branch(boolean b) {
        String value;
        if (b) {
            value = "a";
        } else {
            value = "b";
        }
        return value;
    }

    public String partial(boolean b) {
        String value = "start";
        if (b) value = null;
        return value;
    }

    public String otherScope(boolean b) {
        if (b) {
            String value = null;
            field = value;
        }
        String value = "live";
        return value;
    }

    public String loop(boolean b) {
        String value = "start";
        while (b) {
            value = b ? null : value;
            b = false;
        }
        return value;
    }

    public String dereferenced(String value) {
        value.length();
        return value;
    }

    public String maybeDereferenced(String value, boolean b) {
        boolean enabled = b && value.isEmpty();
        return value;
    }

    public String overwritten(String value) {
        value.length();
        value = null;
        return value;
    }

    public String indirect(boolean b) {
        String value = null;
        value = b ? "present" : value;
        value = value == null ? "backup" : value;
        return value;
    }

    public String assignedTwice(boolean b) {
        String value = null;
        if (b) {
            value = "present";
        }
        value = "after";
        return value;
    }

    public String compound(String value) {
        value += "x";
        return value;
    }

    public String readField() {
        String value = "local";
        this.field = null;
        return value;
    }

    public String after() {
        return "ok";
    }
}
