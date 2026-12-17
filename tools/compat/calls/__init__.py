"""Java call hierarchy project builders and MCP probes."""
from typing import NamedTuple, Callable
from . import (acronyms, anonymous, archive_members, candidates, capacity, chains,
               collisions, constructor_members,
               constructor_origins, constructors, field_readers, fragments, identity, layouts, long_signatures, methods,
               multilingual, numbered, ordering, pairs, qualifiers, raw_types, receivers,
               reflection, reflection_details, resources, scripts, siblings, sdk_initializers,
               sdk_pages, sdk_reflection, sdk_sources, secondary, suffix, targets, unnamed,
               unqualified, window)


class Suite(NamedTuple):
    extend: Callable
    cases: Callable
    description: str


SUITES = {
    'call-candidates': Suite(candidates.extend, candidates.cases, 'Exact and fuzzy Java symbols'),
    'call-multilingual': Suite(multilingual.extend, multilingual.cases,
                               'Java identifiers across scripts and pinyin initials'),
    'call-numbered': Suite(numbered.extend, numbered.cases,
                           'Numbered Java names and repeated initials'),
    'call-ordering': Suite(ordering.extend, ordering.cases,
                           'Ordering of qualified method alternatives'),
    'call-qualifiers': Suite(candidates.extend, qualifiers.cases, 'Java member qualification'),
    'call-collisions': Suite(collisions.extend, collisions.cases, 'Common and rare Java members'),
    'call-targets': Suite(targets.extend, targets.cases, 'Call target identity and qualification'),
    'calls': Suite(methods.extend, methods.cases, 'Java 8 call trees'),
    'call-paths': Suite(methods.extend, methods.paths, 'Subtrees and nested call queries'),
    'call-constructors': Suite(constructors.extend, constructors.cases, 'Java constructor queries'),
    'call-ctor-cross': Suite(constructor_members.extend, constructor_members.cases,
                             'Java type, constructor and method name collisions'),
    'call-ctor-origins': Suite(constructor_origins.extend, constructor_origins.cases,
                               'JDK 8 attachment paths and method bodies'),
    'call-ctor-identity': Suite(identity.extend, identity.cases,
                                'Constructor and same-name method usage counts'),
    'call-suffix': Suite(suffix.extend, suffix.cases, 'Java method suffix and abbreviation matching'),
    'call-archive-members': Suite(archive_members.extend, archive_members.cases,
                                  'Java 8 archive members and short-name windows'),
    'call-anonymous': Suite(anonymous.extend, anonymous.cases,
                            'Anonymous Java classes and enum constants'),
    'call-anonymous-targets': Suite(anonymous.extend, anonymous.targets,
                                    'Anonymous method navigation and tree paths'),
    'call-acronyms': Suite(acronyms.extend, acronyms.cases,
                           'Acronym starts and transitions to another word'),
    'call-receivers': Suite(receivers.extend, receivers.cases, 'Java 8 implicit and explicit receivers'),
    'call-chains': Suite(chains.extend, chains.cases, 'Multilevel Java 8 dispatch'),
    'call-reflection-details': Suite(reflection_details.extend, reflection_details.cases,
                                     'Reflective access, visibility and type erasure'),
    'call-unqualified': Suite(unqualified.extend, unqualified.cases,
                               'Unqualified method abbreviations and word boundaries'),
    'call-pairs': Suite(pairs.extend, pairs.cases, 'Two-letter fragments and initials'),
    'call-fields': Suite(window.extend_fields, window.fields, 'Non-callable members in short search'),
    'call-capacity': Suite(capacity.extend, capacity.cases,
                           'Types interleaved with methods in the symbol provider'),
    'call-window': Suite(window.extend, window.cases, 'Short-name candidate limits'),
    'call-unnamed': Suite(unnamed.extend, unnamed.cases, 'Unnamed package constructors and paths'),
    'call-long-signatures': Suite(long_signatures.extend, long_signatures.cases,
                                  'Signatures and paths with eight or more parameters'),
    'call-layouts': Suite(layouts.extend, layouts.cases,
                          'Cyrillic declarations and keyboard layout fallback'),
    'call-scripts': Suite(scripts.extend, scripts.cases,
                          'Simple case and UTF-16 boundaries in Java identifiers'),
    'call-secondary': Suite(secondary.extend, secondary.cases,
                            'Java 8 SDK classes sharing a source attachment'),
    'call-sdk-sources': Suite(sdk_sources.extend, sdk_sources.cases,
                              'Incoming paths in SDK source-only attachments'),
    'call-raw-types': Suite(raw_types.extend, raw_types.cases, 'Java 8 raw types and bounded methods'),
    'call-siblings': Suite(siblings.extend, siblings.cases, 'Inherited methods through sibling classes'),
    'call-field-readers': Suite(field_readers.extend, field_readers.cases,
                                'Follow field initializers into reads and writes'),
    'call-sdk-initializers': Suite(sdk_initializers.extend, sdk_initializers.cases,
                                   'Caller ownership of Java fields and initializer blocks'),
    'call-sdk-pages': Suite(sdk_pages.extend, sdk_pages.cases,
                            'Paged Java 8 SDK incoming hierarchies'),
    'call-sdk-reflection': Suite(sdk_reflection.extend, sdk_reflection.cases,
                                 'SDK reflection, overriding code and name collisions'),
    'call-reflection': Suite(reflection.extend, reflection.cases, 'Class literal method lookups'),
    'call-resources': Suite(resources.extend, resources.cases,
                            'Dispatch and implicit close of Java 8 resources'),
    'call-fragments': Suite(fragments.extend, fragments.cases,
                            'Lowercase fragments and mixed-case abbreviations'),
    'call-resolution': Suite(constructors.extend, constructors.resolution, 'Overload selection'),
}


def options(group):
    for flag, suite in SUITES.items():
        group.add_argument('--' + flag, dest='hierarchy', action='store_const',
                           const=suite, help=suite.description)
