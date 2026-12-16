package model;

import org.mapstruct.Mapper;
import org.mapstruct.Mapping;

@Mapper
public interface ProfileMapper {
    @Mapping(target = "city", source = "person.address.town")
    @Mapping(target = "nickname", source = "name")
    @Mapping(target = "note", constant = "town")
    View view(Person person);
}
