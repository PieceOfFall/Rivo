package model;

import lombok.AccessLevel;
import lombok.Data;
import lombok.Getter;
import lombok.experimental.Accessors;

@Data
@Accessors(chain = true)
public class Account {
    private boolean isOpen;

    @Getter(AccessLevel.NONE)
    private String code;

    public int getCode() {
        return code.length();
    }
}
