"""Represent a sequence using symbolic references, never saved server IDs."""


class Plan(list):
    def add(self, name, /, **params):
        step = len(self)
        self.append((name, params))

        def result(*keys):
            return {'$result': [step, *keys]}

        return result


def resolve(params, replies):
    if isinstance(params, list):
        return [resolve(item, replies) for item in params]
    if not isinstance(params, dict):
        return params
    if set(params) == {'$result'}:
        step, *keys = params['$result']
        reply = replies[step]
        if reply.get('error', True):
            raise ValueError(f'Failed prerequisite at step {step}')
        value = reply['value']
        for key in keys:
            value = value[key]
        if not isinstance(value, str) or not value:
            raise ValueError(f'Invalid handle from step {step}')
        return value
    return {key: resolve(value, replies) for key, value in params.items()}
