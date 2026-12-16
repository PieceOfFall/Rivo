package model;

import lombok.Getter;
import lombok.Setter;
import lombok.experimental.Accessors;

@Getter
@Setter
@Accessors(fluent = true, prefix = "m")
public class Profile {
    private String mName;
    private boolean mActive;
}
